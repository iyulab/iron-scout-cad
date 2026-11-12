//! Pointing: a coordinate becomes the entity references at that spot.
//!
//! A hit is an entity whose geometry passes within `tolerance` of the
//! point. Every such entity is a hit -- two coincident lines are two hits,
//! and no one of them is preferred. Closed shapes that enclose the point
//! without passing near it are listed separately: a point in the middle of
//! a hole is inside that circle, and saying so is not the same as saying
//! the circle's edge is there.
//!
//! What a block reference draws is searched too: each entity of the block
//! definition is placed through the INSERT's transform (nested references
//! compose), and a hit inside a block names the chain of references it was
//! reached through, since the same definition entity can sit at several
//! places in the drawing. What could not be searched is said so, with the
//! reason. A table (ACAD_TABLE) is a block reference too: its block holds
//! the lines and texts that draw its cells, searched the same way.
//!
//! A layout's overall viewport is not searched: it is the sheet itself as
//! paper space shows it, not something drawn on the sheet, so it would
//! enclose every point of the sheet and say nothing. Its windows onto the
//! model -- the other viewports -- are searched like any closed frame.

use crate::curve::{self, Curve};
use crate::geometry::{
    distance, distance_to_arc, distance_to_line, distance_to_segment, distance_to_segments,
    flat_in_xy, flat_plane, image_frame, in_plane, inverse, mline_lines, shape_contains,
    world_angle, world_xy, xy,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use uncad_model::bulge::{self, Segment};
use uncad_model::model::{
    AcadTableEntity, Confidence, DimensionEntity, Entity, EntityId, HorizontalJustification,
    LeaderLineType, LeaderPath, MLineEntity, MultiLeaderContent, Ref, TableFlow, TableGrid,
    ViewportEntity,
};
use uncad_model::{Affine2, CadDatabase, Point2D, Point3D, PolylineVertex};

use crate::limits::{NotEntered, Walk};

/// One entity at the point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Hit {
    pub id: EntityId,
    /// The DXF type name the model reports for the entity.
    pub entity_type: String,
    /// Distance from the point to the entity's geometry, in the drawing's
    /// own units; `0` when the point is on it. For an entity whose extent
    /// the model does not carry (text, a block reference) this is the
    /// distance to its anchor, and `anchored` says so: a block reference's
    /// or a table's insertion point; a text's start point, or, for a text aligned on an
    /// alignment point, the nearer of the two -- and for aligned or fit text,
    /// which runs from one to the other, the baseline between them; a text
    /// block's or a feature control frame's insertion point. A dimension's
    /// distance is to the nearest of what its block draws, anchored when
    /// that nearest is a text.
    pub distance: f64,
    /// `true` when `distance` is to an anchor rather than to the entity's
    /// drawn geometry.
    pub anchored: bool,
    pub confidence: Confidence,
    /// `true` when the drawing hides what was hit: the entity is marked
    /// invisible (DXF 60), or a block reference it was reached through is --
    /// a hidden reference hides everything it draws. The entity is still
    /// reported, since the file does contain it there; whether a hidden
    /// entity counts is the caller's decision.
    #[serde(default)]
    pub invisible: bool,
    /// The block references the entity was reached through, outermost
    /// first: empty for an entity of the drawing's own space, one ID per
    /// INSERT or table for an entity of a block definition. The entity's
    /// geometry was placed through these references' transforms before
    /// measuring.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<EntityId>,
    /// The space the entity is drawn in -- `*Model_Space`, or a
    /// `*Paper_Space` sheet, as the summary's extents name them -- for an
    /// entity inside a block, the space of the outermost block reference.
    /// Every space is searched at once, and each has coordinates of its own:
    /// a caller pointing into one space keeps the hits of that space. Absent
    /// when the drawing lists no space block that holds the entity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
    /// For a curve measured through chords (an ELLIPSE, a SPLINE): how far
    /// the curve can be from the chords, so its true distance from the
    /// point is `distance` give or take this much. The chords are cut
    /// finely enough for this to be a thousandth of the tolerance, unless
    /// the curve would need more chords than the search takes. Absent for
    /// geometry measured exactly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<f64>,
}

/// Why an entity, or what a block reference draws, was not searched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[non_exhaustive]
pub enum NotSearchedReason {
    /// The INSERT or table carries no block reference.
    BlockReferenceAbsent,
    /// The INSERT's or table's block reference points at nothing the
    /// drawing answers to.
    BlockReferenceUnresolved,
    /// The block name resolves but no block record of that name exists.
    BlockUndefined,
    /// The placement of this entity is not one this crate measures in: the
    /// composed block placement is not a similarity (it scales the axes
    /// differently, or mirrors) for a circle, an arc or a polyline with arc
    /// segments -- a circle would be drawn as an ellipse -- or the circle,
    /// arc, polyline, text, hatch or block reference is written on a plane
    /// tilted out of the world's (a plane facing up or down, a mirror copy's
    /// included, is measured). This crate does not guess where it is drawn.
    NonSimilarPlacement,
    /// The block reference sits inside 20 others, deeper than the search
    /// follows.
    NestingTooDeep,
    /// The block reference draws a block already being searched -- it draws
    /// itself, and following it would never end. What the block draws was
    /// searched once, where the outer reference put it.
    BlockReferenceCycle,
    /// The block would take the search past the ten million entities it
    /// meets inside expanded blocks in one call.
    BlockReferenceBudgetExhausted,
    /// The INSERT's grid has no cell, so it places its block nowhere.
    BlockReferenceEmptyGrid,
    /// The INSERT's block is clipped to a boundary. What the block draws is
    /// shown only inside it, and this crate does not cut the block's curves
    /// at the boundary, so a point in the block's area could be answered with
    /// something the drawing does not show.
    BlockReferenceClipped,
    /// The file does not define the curve to measure: a SPLINE stored only
    /// by the points it passes through, or whose control points, knots and
    /// weights do not make a curve; a LEADER whose path is a spline through
    /// its vertices, or that does not say whether its path is straight or a
    /// spline; an ELLIPSE whose normal names no plane; an ARC whose
    /// start and end angles are equal, which the format leaves as either the
    /// whole circle or nothing ([`ArcEntity::sweep`](uncad_model::model::ArcEntity::sweep)); a HATCH
    /// with a boundary edge of such a spline. The program that draws such a
    /// curve fits or picks one; this crate does not guess which.
    CurveUndefined,
    /// A rational SPLINE, or a HATCH with a rational spline edge -- its
    /// weights differ. Its points are known, but
    /// this crate cannot bound how far the curve strays between them, so it
    /// gives no distance rather than one it cannot vouch for.
    CurveBoundUnknown,
    /// An MLINE whose style is not in the drawing (or has no lines), or
    /// whose scale the model was not given: the style's offsets, at that
    /// scale, are where its lines run, and this crate does not guess them.
    StyleUndefined,
    /// The model gives this entity nothing to measure: a polyline with
    /// fewer than two vertices, a multileader whose every line has fewer
    /// than two points, a body none of whose edges could be read, a hatch
    /// with no boundary segment, a raster image whose frame encloses
    /// nothing. The type is one this crate measures; this entity carries
    /// no geometry for it -- the reader's diagnostics may say why.
    NoGeometry,
    /// The point is at a table, but which of its cells holds it is not
    /// known: the drawing's reader did not read the table's grid, or the
    /// way its rows run from its insertion point (the model's `flow`), and
    /// this crate does not guess either.
    TableCellsUnknown,
}

/// An entity, or a block reference's contents, that the search did not
/// look at -- so that "no hit" is never silently "not looked at".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct NotSearched {
    pub id: EntityId,
    pub entity_type: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<EntityId>,
    pub reason: NotSearchedReason,
    /// The space it is in, as [`Hit::space`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
}

/// What is at a point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct HitTest {
    /// Entities whose geometry is within the tolerance, nearest first, then
    /// by reference ID, then by the chain they were reached through. Never
    /// narrowed to one: a caller that needs a single entity decides, or
    /// asks with a smaller tolerance.
    pub hits: Vec<Hit>,
    /// Closed entities that enclose the point (a circle, a closed polyline)
    /// and are not already in `hits`, by reference ID. Their `distance` is
    /// to the boundary.
    pub enclosing: Vec<Hit>,
    /// Entity types present in the drawing that this crate cannot
    /// hit-test yet, so that "no hit" is never silently "not looked at".
    /// Sorted, each once. An entity of a type this crate does measure, but
    /// that cannot be measured itself, is in `not_searched` instead, with
    /// its reason.
    pub unsupported: Vec<String>,
    /// Entities and block contents the search did not look at, each with
    /// its reason, by reference ID then chain.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_searched: Vec<NotSearched>,
    /// How many hits there were before [`HitTest::limited`] kept the
    /// nearest; absent when nothing was left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hits_total: Option<usize>,
    /// The cells that hold the point: for each table (ACAD_TABLE) -- of a
    /// space, or drawn by a block reference -- whose grid the point lies
    /// in, the row and column of the cell holding it, counted from 0 from
    /// the first row (the top row when the table's rows run down, the
    /// bottom row when they run up -- see the model's `TableFlow`) and the
    /// left column. A merged cell is named by its first row and column; a
    /// point on the edge between cells names each. Where a table's cells
    /// lie follows from its grid, the way its rows run and its placement;
    /// a table missing either of the first two is in `not_searched`
    /// ([`NotSearchedReason::TableCellsUnknown`]) when the point is at it.
    /// By table reference ID, then chain, row and column.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub table_cells: Vec<TableCellHit>,
}

/// The cell of a table that holds the point. See [`HitTest::table_cells`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TableCellHit {
    /// The table's reference ID.
    pub table: EntityId,
    /// The block references the table was reached through, outermost
    /// first, as [`Hit::via`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<EntityId>,
    pub row: usize,
    pub column: usize,
    /// The space the table is in, as [`Hit::space`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
}

impl HitTest {
    /// Keeps the `n` nearest hits and says how many there were in
    /// [`Self::hits_total`] -- a wide search in a dense drawing otherwise
    /// answers with most of it. `enclosing` and the rest are kept whole.
    pub fn limited(mut self, n: usize) -> HitTest {
        if self.hits.len() > n {
            self.hits_total = Some(self.hits.len());
            self.hits.truncate(n);
        }
        self
    }
}

/// Where a point's geometry is, for one entity.
enum Where {
    /// Distance to the drawn geometry, and whether the point is inside a
    /// closed shape.
    Geometry {
        distance: f64,
        inside: bool,
    },
    /// Distance to chords of a curve, which stays within `within` of them.
    Chords {
        distance: f64,
        inside: bool,
        within: f64,
    },
    /// Distance to an anchor (the model carries no extent).
    Anchor(f64),
    Unsupported,
    NotSearched(NotSearchedReason),
    /// Not an element at all: a layout's overall viewport, the sheet itself.
    Sheet,
}

/// Where what a MULTILEADER points out is placed, in world coordinates: its
/// text's or its block's location.
fn multileader_content_at(m: &uncad_model::model::MultiLeaderEntity) -> Option<Point3D> {
    match m.content.as_ref()? {
        MultiLeaderContent::MText(t) => Some(t.location),
        MultiLeaderContent::Block(b) => Some(b.location),
    }
}

/// Distance from `p` to where a line of text is anchored, placed through
/// `t`. Aligned or fit text runs from its start point to its alignment
/// point, so its anchor is the baseline between them. Any other aligned text
/// answers to its alignment point, while its start point is where the
/// writing program computed it to begin -- both are where the text is, and
/// the nearer counts. Text with no alignment point has its start point.
fn text_anchor_distance(
    p: Point2D,
    t: &Affine2,
    start: Point2D,
    alignment_point: Option<Point2D>,
    horizontal: HorizontalJustification,
) -> f64 {
    let start = t.apply(start);
    match alignment_point.map(|a| t.apply(a)) {
        None => distance(p, start),
        Some(end)
            if matches!(
                horizontal,
                HorizontalJustification::Aligned | HorizontalJustification::Fit
            ) =>
        {
            distance_to_segment(p, start, end)
        }
        Some(point) => distance(p, start).min(distance(p, point)),
    }
}

/// Measures `entity`, placed through `t`, against `p`. `scale` is the
/// similarity scale of `t` when it has one; `tolerance` is how finely a
/// curve is cut into chords.
fn locate(entity: &Entity, p: Point2D, t: &Affine2, scale: Option<f64>, tolerance: f64) -> Where {
    let at = |q| t.apply(q);
    match entity {
        Entity::Line(l) => Where::Geometry {
            distance: crate::geometry::distance_to_segment(
                p,
                at(xy(l.start_point)),
                at(xy(l.end_point)),
            ),
            inside: false,
        },
        Entity::Circle(c) => locate_circle(c, p, t, scale),
        Entity::Arc(a) => locate_arc(a, p, t, scale),
        Entity::LwPolyline(pl) | Entity::Polyline2D(pl) => locate_lw_polyline(pl, p, t, scale),
        Entity::Point(pt) => Where::Geometry {
            distance: distance(p, at(xy(pt.position))),
            inside: false,
        },
        Entity::Text(e) => locate_text(e, p, t),
        Entity::Attrib(a) => locate_attrib(a, p, t),
        Entity::Attdef(a) => Where::Anchor(text_anchor_distance(
            p,
            t,
            a.start_point,
            a.alignment_point,
            a.horizontal_justification,
        )),
        Entity::Insert(i) => Where::Anchor(distance(p, at(xy(i.insertion_point)))),
        Entity::AcadTable(a) => Where::Anchor(distance(p, at(xy(a.insertion_point)))),
        // MTEXT and TOLERANCE carry their insertion point in world
        // coordinates; the extent of what they draw depends on a font the
        // model does not carry.
        Entity::MText(m) => Where::Anchor(distance(p, at(xy(m.insertion_point)))),
        Entity::Tolerance(f) => Where::Anchor(distance(p, at(xy(f.insertion_point)))),
        Entity::Solid(s) | Entity::Trace(s) => locate_solid(s, p, t),
        Entity::Face3D(f) => locate_face3_d(f, p, t),
        Entity::Wipeout(w) => {
            let boundary: Vec<Point2D> = w.boundary.iter().map(|&q| at(q)).collect();
            outline(p, &boundary, true)
        }
        Entity::Leader(l) if l.path_type == Some(LeaderPath::Straight) => {
            let vertices: Vec<Point2D> = l.vertices.iter().map(|&v| at(xy(v))).collect();
            outline(p, &vertices, false)
        }
        // A spline path is fitted through the vertices by the program that
        // draws it, and a path whose kind the file does not state could be
        // either.
        Entity::Leader(_) => Where::NotSearched(NotSearchedReason::CurveUndefined),
        // Seen from above, as a LINE is: the curve's points are world
        // coordinates, so a tilted plane needs no plane of its own here.
        Entity::Ellipse(el) => {
            let full = el.sweep() == std::f64::consts::TAU;
            chords(p, curve::ellipse(el, t, tolerance), full)
        }
        Entity::Spline(s) => chords(p, curve::spline(s, t, tolerance), false),
        // A spline is fitted through the points by the program that draws
        // it, and a type the model does not know could be either -- as for
        // a LEADER's path. What it points out is still where the record
        // says, and is found there.
        Entity::MultiLeader(m)
            if !matches!(
                m.line_type,
                Some(LeaderLineType::Straight | LeaderLineType::Invisible)
            ) && !m.drawn_lines().is_empty() =>
        {
            match multileader_content_at(m) {
                Some(c) => Where::Anchor(distance(p, at(xy(c)))),
                None => Where::NotSearched(NotSearchedReason::CurveUndefined),
            }
        }
        // Where the model says it is drawn: each line on to its root's last
        // leader line point, unless the lines have no type, and each dogleg.
        Entity::MultiLeader(m) => locate_multi_leader(m, p, t),
        // Its boundary, in its own plane, where the renderer outlines it: a
        // point inside the area it bounds is enclosed by it.
        Entity::Hatch(h) => locate_hatch(h, p, t, tolerance),
        // A construction line, seen from above as a LINE is: from its base
        // point one way (RAY) or both (XLINE). One that runs straight up is
        // its base point in plan.
        Entity::Ray(r) | Entity::XLine(r) => locate_ray(r, entity, p, t),
        // Where the light is, as a POINT is where it is: its target is where
        // it aims, not where it sits.
        Entity::Light(l) => Where::Geometry {
            distance: distance(p, at(xy(l.position))),
            inside: false,
        },
        // Its vertices are world coordinates; seen from above, as a LINE is.
        Entity::Polyline3D(pl) => {
            let vertices: Vec<Point2D> = pl.vertices.iter().map(|&v| at(xy(v))).collect();
            outline(p, &vertices, pl.closed)
        }
        // The frame on the sheet; what it shows of the model is not searched
        // here -- that is model space, with coordinates of its own.
        Entity::Viewport(v) if is_overall(v) => Where::Sheet,
        Entity::Viewport(v) => locate_viewport(v, p, t),
        Entity::Image(i) => match image_frame(i) {
            Some(frame) => {
                let frame: Vec<Point2D> = frame.into_iter().map(at).collect();
                outline(p, &frame, true)
            }
            None => Where::NotSearched(NotSearchedReason::NoGeometry),
        },
        // A profile in one plane parallel to the world's is drawn seen from
        // above. One with depth is drawn in a projection whose coordinates
        // are not the drawing's, so there is nothing in plan to point at.
        Entity::Solid3D(s)
        | Entity::Region(s)
        | Entity::PolylinePFace(s)
        | Entity::PolylineMesh(s)
            if s.wireframe_edges.is_empty() =>
        {
            Where::NotSearched(NotSearchedReason::NoGeometry)
        }
        Entity::Solid3D(s)
        | Entity::Region(s)
        | Entity::PolylinePFace(s)
        | Entity::PolylineMesh(s)
            if flat_in_xy(&s.wireframe_edges) =>
        {
            let distance = s
                .wireframe_edges
                .iter()
                .map(|[a, b]| distance_to_segment(p, at(xy(*a)), at(xy(*b))))
                .fold(f64::INFINITY, f64::min);
            Where::Geometry {
                distance,
                inside: false,
            }
        }
        _ => Where::Unsupported,
    }
}

/// Where the point `p` lies against one Circle entity.
fn locate_circle(
    c: &uncad_model::model::CircleEntity,
    p: Point2D,
    t: &Affine2,
    scale: Option<f64>,
) -> Where {
    let at = |q| t.apply(q);
    let (Some(plane), Some(s)) = (flat_plane(c.extrusion), scale) else {
        return Where::NotSearched(NotSearchedReason::NonSimilarPlacement);
    };
    let r = c.radius * s;
    let d = distance(p, at(world_xy(plane, c.center)));
    Where::Geometry {
        distance: (d - r).abs(),
        inside: d < r,
    }
}

/// Where the point `p` lies against one Arc entity.
fn locate_arc(
    a: &uncad_model::model::ArcEntity,
    p: Point2D,
    t: &Affine2,
    scale: Option<f64>,
) -> Where {
    let at = |q| t.apply(q);
    let (Some(plane), Some(s)) = (flat_plane(a.extrusion), scale) else {
        return Where::NotSearched(NotSearchedReason::NonSimilarPlacement);
    };
    // An arc whose angles are equal has no sweep: the file does not
    // say whether it is the whole circle or nothing.
    let Some(sweep) = a.sweep() else {
        return Where::NotSearched(NotSearchedReason::CurveUndefined);
    };
    // Seen from below (a mirror copy's plane) the arc's own
    // counter-clockwise sweep runs clockwise in the world, so its
    // world start is where its own end is.
    let start = if plane.z_axis().z < 0.0 {
        world_angle(plane, a.end_angle)
    } else {
        world_angle(plane, a.start_angle)
    };
    let turn = t.rotation();
    Where::Geometry {
        distance: distance_to_arc(
            p,
            at(world_xy(plane, a.center)),
            a.radius * s,
            start + turn,
            sweep,
        ),
        inside: false,
    }
}

/// Where the point `p` lies against one LwPolyline / Polyline2D entity.
fn locate_lw_polyline(
    pl: &uncad_model::model::LwPolylineEntity,
    p: Point2D,
    t: &Affine2,
    scale: Option<f64>,
) -> Where {
    let at = |q| t.apply(q);
    let Some(plane) = flat_plane(pl.extrusion) else {
        return Where::NotSearched(NotSearchedReason::NonSimilarPlacement);
    };
    let has_arcs = pl.vertices.iter().any(|v| v.bulge != 0.0);
    if has_arcs && scale.is_none() {
        return Where::NotSearched(NotSearchedReason::NonSimilarPlacement);
    }
    // Each vertex taken to the world and through the placement. A
    // bulge's sign is its arc's turning direction, which a mirror
    // copy's plane reverses and a similarity keeps.
    let turning = plane.z_axis().z.signum();
    let placed: Vec<PolylineVertex> = pl
        .vertices
        .iter()
        .map(|v| PolylineVertex {
            point: at(world_xy(
                plane,
                Point3D {
                    x: v.point.x,
                    y: v.point.y,
                    z: pl.elevation,
                },
            )),
            bulge: v.bulge * turning,
            ..*v
        })
        .collect();
    let segments: Vec<Segment> = bulge::segments(&placed, pl.closed).collect();
    match distance_to_segments(p, &segments) {
        Some(distance) => Where::Geometry {
            distance,
            inside: pl.closed && shape_contains(p, &segments),
        },
        None => Where::NotSearched(NotSearchedReason::NoGeometry),
    }
}

/// Where the point `p` lies against one Text entity.
fn locate_text(e: &uncad_model::model::TextEntity, p: Point2D, t: &Affine2) -> Where {
    match in_plane(e.extrusion, t) {
        Some(t) => Where::Anchor(text_anchor_distance(
            p,
            &t,
            e.start_point,
            e.alignment_point,
            e.horizontal_justification,
        )),
        None => Where::NotSearched(NotSearchedReason::NonSimilarPlacement),
    }
}

/// Where the point `p` lies against one Attrib entity.
fn locate_attrib(a: &uncad_model::model::AttribEntity, p: Point2D, t: &Affine2) -> Where {
    match in_plane(a.extrusion, t) {
        Some(t) => Where::Anchor(text_anchor_distance(
            p,
            &t,
            a.start_point,
            a.alignment_point,
            a.horizontal_justification,
        )),
        None => Where::NotSearched(NotSearchedReason::NonSimilarPlacement),
    }
}

/// Where the point `p` lies against one Solid / Trace entity.
fn locate_solid(s: &uncad_model::model::SolidEntity, p: Point2D, t: &Affine2) -> Where {
    let at = |q| t.apply(q);
    let Some(plane) = flat_plane(s.extrusion) else {
        return Where::NotSearched(NotSearchedReason::NonSimilarPlacement);
    };
    let corner = |c: Point2D| {
        at(world_xy(
            plane,
            Point3D {
                x: c.x,
                y: c.y,
                z: s.elevation,
            },
        ))
    };
    // Filled through its corners in 1-2-4-3 order.
    outline(
        p,
        &[
            corner(s.corner1),
            corner(s.corner2),
            corner(s.corner4),
            corner(s.corner3),
        ],
        true,
    )
}

/// Where the point `p` lies against one Face3D entity.
fn locate_face3_d(f: &uncad_model::model::Face3DEntity, p: Point2D, t: &Affine2) -> Where {
    let at = |q| t.apply(q);
    // Only the edges the file draws; seen from above, as a LINE is.
    let corners = [f.corner1, f.corner2, f.corner3, f.corner4].map(|c| at(xy(c)));
    let distance = (0..4)
        .filter(|&i| !f.invisible_edges[i])
        .map(|i| distance_to_segment(p, corners[i], corners[(i + 1) % 4]))
        .fold(f64::INFINITY, f64::min);
    Where::Geometry {
        distance,
        inside: false,
    }
}

/// Where the model says it is drawn: each line on to its root's last
/// leader line point, unless the lines have no type, and each dogleg.
fn locate_multi_leader(
    m: &uncad_model::model::MultiLeaderEntity,
    p: Point2D,
    t: &Affine2,
) -> Where {
    let at = |q| t.apply(q);
    let doglegs = m.doglegs().into_iter().map(Vec::from);
    let lines = match m.line_type {
        Some(LeaderLineType::Invisible) => Vec::new(),
        _ => m.drawn_lines(),
    };
    let lines = lines
        .into_iter()
        .chain(doglegs)
        .map(|line| line.iter().map(|&v| at(xy(v))).collect::<Vec<_>>())
        .filter_map(|line| straight_distance(p, &line, false))
        .reduce(f64::min);
    // What it points out is anchored where the record places it, as
    // an MTEXT's text or a block reference's block is: the nearer of
    // the lines and that anchor is where the point meets it.
    let content = multileader_content_at(m).map(|c| distance(p, at(xy(c))));
    match (lines, content) {
        (Some(d), Some(a)) if a < d => Where::Anchor(a),
        (Some(distance), _) => Where::Geometry {
            distance,
            inside: false,
        },
        (None, Some(a)) => Where::Anchor(a),
        (None, None) => Where::NotSearched(NotSearchedReason::NoGeometry),
    }
}

/// Its boundary, in its own plane, where the renderer outlines it: a
/// point inside the area it bounds is enclosed by it.
fn locate_hatch(
    h: &uncad_model::model::HatchEntity,
    p: Point2D,
    t: &Affine2,
    tolerance: f64,
) -> Where {
    match crate::boundary::hatch(h, t, tolerance) {
        Err(reason) => Where::NotSearched(reason),
        Ok(boundary) => match boundary.distance(p) {
            None => Where::NotSearched(NotSearchedReason::NoGeometry),
            Some(distance) => {
                let inside = boundary.contains(p);
                match boundary.within {
                    Some(within) => Where::Chords {
                        distance,
                        inside,
                        within,
                    },
                    None => Where::Geometry { distance, inside },
                }
            }
        },
    }
}

/// A construction line, seen from above as a LINE is: from its base
/// point one way (RAY) or both (XLINE). One that runs straight up is
/// its base point in plan.
fn locate_ray(
    r: &uncad_model::model::RayEntity,
    entity: &Entity,
    p: Point2D,
    t: &Affine2,
) -> Where {
    let at = |q| t.apply(q);
    let base = at(xy(r.point));
    let toward = at(Point2D {
        x: r.point.x + r.vector.x,
        y: r.point.y + r.vector.y,
    });
    Where::Geometry {
        distance: distance_to_line(p, base, toward, matches!(entity, Entity::Ray(_))),
        inside: false,
    }
}

/// Where the point `p` lies against one Viewport entity.
fn locate_viewport(v: &uncad_model::model::ViewportEntity, p: Point2D, t: &Affine2) -> Where {
    let at = |q| t.apply(q);
    let (hw, hh) = (v.width / 2.0, v.height / 2.0);
    let corner = |sx: f64, sy: f64| {
        at(Point2D {
            x: v.center.x + sx * hw,
            y: v.center.y + sy * hh,
        })
    };
    outline(
        p,
        &[
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ],
        true,
    )
}

/// Whether `vp` is its layout's overall viewport: the sheet as paper space
/// shows it, not a window onto the model. The DXF numbers it 1; the binary
/// format stores no number, and a DXF from R2000 on writes 0 for every
/// viewport of a layout that is not the current one -- no number either.
/// Without one it is the viewport whose view is itself: as tall as its
/// frame, centred on the frame's centre, untwisted.
fn is_overall(vp: &ViewportEntity) -> bool {
    match vp.viewport_id {
        Some(id) if id > 0 => id == 1,
        _ => vp.view.is_some_and(|view| {
            let tol = 1e-6 * vp.height.abs().max(1.0);
            (view.height - vp.height).abs() < tol
                && (view.center.x - vp.center.x).abs() < tol
                && (view.center.y - vp.center.y).abs() < tol
                && view.twist.abs() < 1e-9
        }),
    }
}

/// A curve's chords as a [`Where`]: a closed one encloses what lies inside
/// it.
fn chords(p: Point2D, curve: Curve, closed: bool) -> Where {
    match curve {
        Curve::Chords(c) => match outline(p, &c.points, closed) {
            Where::Geometry { distance, inside } => Where::Chords {
                distance,
                inside,
                within: c.within,
            },
            other => other,
        },
        Curve::Undefined => Where::NotSearched(NotSearchedReason::CurveUndefined),
        Curve::BoundUnknown => Where::NotSearched(NotSearchedReason::CurveBoundUnknown),
    }
}

/// Distance from `p` to the straight segments through `points`, closing the
/// last back to the first when `closed`; `None` for fewer than two points.
fn straight_distance(p: Point2D, points: &[Point2D], closed: bool) -> Option<f64> {
    let vertices: Vec<PolylineVertex> = points
        .iter()
        .map(|&q| PolylineVertex::straight(q))
        .collect();
    let segments: Vec<Segment> = bulge::segments(&vertices, closed).collect();
    distance_to_segments(p, &segments)
}

/// The straight outline through `points` as a [`Where`]: a closed outline
/// encloses what lies inside it. Fewer than two points give nothing to
/// measure.
fn outline(p: Point2D, points: &[Point2D], closed: bool) -> Where {
    let vertices: Vec<PolylineVertex> = points
        .iter()
        .map(|&q| PolylineVertex::straight(q))
        .collect();
    let segments: Vec<Segment> = bulge::segments(&vertices, closed).collect();
    match distance_to_segments(p, &segments) {
        Some(distance) => Where::Geometry {
            distance,
            inside: closed && shape_contains(p, &segments),
        },
        None => Where::NotSearched(NotSearchedReason::NoGeometry),
    }
}

struct Search<'a> {
    db: &'a CadDatabase,
    point: Point2D,
    tolerance: f64,
    hits: Vec<Hit>,
    enclosing: Vec<Hit>,
    unsupported: BTreeSet<String>,
    not_searched: Vec<NotSearched>,
    /// The blocks being searched, and what expanding them has cost.
    blocks: Walk,
    /// How many of the block references on the current path are marked
    /// invisible.
    hidden_refs: usize,
    /// The space block each entity of the drawing's own spaces is in.
    spaces: BTreeMap<EntityId, &'a str>,
    table_cells: Vec<TableCellHit>,
    /// Tables met whose cells could not be placed, with their chain and
    /// space: said so if the point turns out to be at one.
    unplaced_tables: Vec<NotSearched>,
}

impl Search<'_> {
    fn entities(&mut self, entities: &[Entity], t: &Affine2, via: &mut Vec<EntityId>) {
        let scale = t.similarity_scale();
        for entity in entities {
            let common = entity.common();
            let invisible = common.invisible || self.hidden_refs > 0;
            let space = self.space_of(common.id, via);
            let hit = |distance: f64, anchored: bool, within: Option<f64>| Hit {
                id: common.id,
                entity_type: entity.type_name().to_string(),
                distance,
                anchored,
                confidence: common.confidence,
                invisible,
                via: via.clone(),
                space: space.clone(),
                within,
            };
            let place = match entity {
                Entity::Dimension(d) => self.locate_dimension(d, t, scale),
                Entity::MLine(l) => self.locate_mline(l, t),
                _ => locate(entity, self.point, t, scale, self.tolerance),
            };
            match place {
                Where::Geometry { distance, inside } => {
                    if distance <= self.tolerance {
                        self.hits.push(hit(distance, false, None));
                    } else if inside {
                        self.enclosing.push(hit(distance, false, None));
                    }
                }
                Where::Chords {
                    distance,
                    inside,
                    within,
                } => {
                    if distance <= self.tolerance {
                        self.hits.push(hit(distance, false, Some(within)));
                    } else if inside {
                        self.enclosing.push(hit(distance, false, Some(within)));
                    }
                }
                Where::Anchor(distance) => {
                    if distance <= self.tolerance {
                        self.hits.push(hit(distance, true, None));
                    }
                }
                Where::Unsupported => {
                    self.unsupported.insert(entity.type_name().to_string());
                }
                Where::NotSearched(reason) => self.not_searched.push(NotSearched {
                    id: common.id,
                    entity_type: entity.type_name().to_string(),
                    via: via.clone(),
                    reason,
                    space: space.clone(),
                }),
                Where::Sheet => {}
            }
            match entity {
                // Each cell of a grid is a placement of the block, and its
                // own insertion point an anchor.
                Entity::Insert(insert) if crate::limits::clipped(insert) => {
                    self.not_searched.push(NotSearched {
                        id: common.id,
                        entity_type: entity.type_name().to_string(),
                        via: via.clone(),
                        reason: NotSearchedReason::BlockReferenceClipped,
                        space: space.clone(),
                    });
                }
                Entity::Insert(insert) => {
                    let mut any = false;
                    for (column, row) in insert.cells() {
                        any = true;
                        if (column, row) != (0, 0) {
                            let offset = insert.cell_offset(column, row);
                            let anchor = distance(
                                self.point,
                                t.apply(Point2D {
                                    x: insert.insertion_point.x + offset.x,
                                    y: insert.insertion_point.y + offset.y,
                                }),
                            );
                            if anchor <= self.tolerance {
                                self.hits.push(Hit {
                                    id: common.id,
                                    entity_type: entity.type_name().to_string(),
                                    distance: anchor,
                                    anchored: true,
                                    confidence: common.confidence,
                                    invisible,
                                    via: via.clone(),
                                    space: space.clone(),
                                    within: None,
                                });
                            }
                        }
                        let followed = self.follow(
                            entity,
                            &insert.block_name,
                            |base| insert.world_transform_at(base, column, row),
                            t,
                            via,
                        );
                        if !followed {
                            break;
                        }
                    }
                    if !any {
                        self.not_searched.push(NotSearched {
                            id: common.id,
                            entity_type: entity.type_name().to_string(),
                            via: via.clone(),
                            reason: NotSearchedReason::BlockReferenceEmptyGrid,
                            space: space.clone(),
                        });
                    }
                }
                // A table's block holds what the table draws, placed as
                // though based at the origin -- where the renderer places it.
                Entity::AcadTable(table) => {
                    self.cells_of(table, t, via);
                    self.follow(
                        entity,
                        &table.block_name,
                        |_| {
                            Some(Affine2::placement(
                                xy(table.insertion_point),
                                table.scale.x,
                                table.scale.y,
                                table.rotation,
                            ))
                        },
                        t,
                        via,
                    );
                }
                _ => {}
            }
        }
    }

    /// A dimension is where it is drawn and where the file says it is: the
    /// entities of its block, which the file already places in world
    /// coordinates, measured through `t` alone, and the middle of its text
    /// (DXF 11) and the point it was built on (DXF 10), which the file states
    /// beside the block. The nearest of these is the dimension's distance --
    /// an anchor when it is one of the two stated points or a text of the
    /// block.
    fn locate_dimension(&self, d: &DimensionEntity, t: &Affine2, scale: Option<f64>) -> Where {
        let at = |q| t.apply(q);
        let drawn = match &d.block_name {
            Ref::Resolved(name) => self.db.tables.block_records.get(name),
            _ => None,
        };
        let text = (distance(self.point, at(d.text_midpoint)), true, None);
        let built_on = d
            .definition_point
            .map(|q| (distance(self.point, at(xy(q))), true, None));
        let nearer = |a: (f64, bool, Option<f64>), b: (f64, bool, Option<f64>)| {
            // At equal distance the drawn geometry wins, so a point on a line
            // is not reported as merely near an anchor.
            if b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)).is_lt() {
                b
            } else {
                a
            }
        };
        let nearest = drawn
            .into_iter()
            .flat_map(|block| &block.entities)
            .filter_map(|e| match locate(e, self.point, t, scale, self.tolerance) {
                Where::Geometry { distance, .. } => Some((distance, false, None)),
                Where::Chords {
                    distance, within, ..
                } => Some((distance, false, Some(within))),
                Where::Anchor(distance) => Some((distance, true, None)),
                Where::Unsupported | Where::NotSearched(_) | Where::Sheet => None,
            })
            .chain(built_on)
            .fold(text, nearer);
        match nearest {
            (distance, false, Some(within)) => Where::Chords {
                distance,
                inside: false,
                within,
            },
            (distance, false, None) => Where::Geometry {
                distance,
                inside: false,
            },
            (distance, true, _) => Where::Anchor(distance),
        }
    }

    /// An MLINE is its parallel lines: the style's offsets, at the MLINE's
    /// scale, from the centerline along each vertex's miter direction --
    /// seen from above, as a LINE is. Without its style or its scale, where
    /// the lines run is not known.
    fn locate_mline(&self, l: &MLineEntity, t: &Affine2) -> Where {
        let Some(lines) = mline_lines(l, &self.db.tables) else {
            return Where::NotSearched(NotSearchedReason::StyleUndefined);
        };
        let distance = lines
            .iter()
            .map(|line| line.iter().map(|&q| t.apply(q)).collect::<Vec<_>>())
            .filter_map(|line| straight_distance(self.point, &line, l.closed))
            .reduce(f64::min);
        match distance {
            Some(distance) => Where::Geometry {
                distance,
                inside: false,
            },
            None => Where::NotSearched(NotSearchedReason::NoGeometry),
        }
    }

    /// The space of the entity `id` reached through `via`: that of the
    /// outermost block reference, or of the entity itself at the top level.
    fn space_of(&self, id: EntityId, via: &[EntityId]) -> Option<String> {
        let top = via.first().copied().unwrap_or(id);
        self.spaces.get(&top).map(|s| s.to_string())
    }

    /// Names the cells of `table`, placed through `t`, that hold the point
    /// -- or, when its grid or the way its rows run is not known, keeps it
    /// to be named as not searched if the point is at it.
    fn cells_of(&mut self, table: &AcadTableEntity, t: &Affine2, via: &[EntityId]) {
        let id = table.common.id;
        let space = self.space_of(id, via);
        let placed = Affine2::placement(
            xy(table.insertion_point),
            table.scale.x,
            table.scale.y,
            table.rotation,
        )
        .then(t);
        let (Some(grid), Some(flow), Some(back)) = (&table.grid, table.flow, inverse(&placed))
        else {
            self.unplaced_tables.push(NotSearched {
                id,
                entity_type: "ACAD_TABLE".to_string(),
                via: via.to_vec(),
                reason: NotSearchedReason::TableCellsUnknown,
                space,
            });
            return;
        };
        // The point in the table's own coordinates: x along its columns from
        // the insertion point, y up.
        let q = back.apply(self.point);
        let xs = edges(grid.column_widths.iter().copied());
        let ys = edges(grid.rows.iter().map(|r| r.height));
        let holds = |v: f64, lo: f64, hi: f64| lo <= v && v <= hi;
        let columns: Vec<usize> = (0..grid.column_widths.len())
            .filter(|&j| holds(q.x, xs[j], xs[j + 1]))
            .collect();
        let rows = (0..grid.rows.len()).filter(|&i| match flow {
            TableFlow::Down => holds(q.y, -ys[i + 1], -ys[i]),
            TableFlow::Up => holds(q.y, ys[i], ys[i + 1]),
        });
        let mut cells = BTreeSet::new();
        for i in rows {
            for &j in &columns {
                cells.insert(merged_cell(grid, i, j));
            }
        }
        self.table_cells
            .extend(cells.into_iter().map(|(row, column)| TableCellHit {
                table: id,
                via: via.to_vec(),
                row,
                column,
                space: space.clone(),
            }));
    }

    /// Searches what the block reference `owner` (an INSERT or a table)
    /// draws: the entities of the block it names, placed through its own
    /// transform -- `own`, given the block's base point -- and then `t`.
    fn follow(
        &mut self,
        owner: &Entity,
        block_name: &Ref<String>,
        own: impl FnOnce(Point3D) -> Option<Affine2>,
        t: &Affine2,
        via: &mut Vec<EntityId>,
    ) -> bool {
        let common = owner.common();
        let space = self.space_of(common.id, via);
        let not = |reason| NotSearched {
            id: common.id,
            entity_type: owner.type_name().to_string(),
            via: via.clone(),
            reason,
            space: space.clone(),
        };
        // A block placed in a plane tilted out of the world's has no exact
        // 2D placement, so its contents are not measured -- and said so.
        let (block, own) = match self
            .blocks
            .enter(&self.db.tables, block_name, |b| own(b.base_point))
        {
            Ok(entered) => entered,
            Err(why) => {
                self.not_searched.push(not(match why {
                    NotEntered::Absent => NotSearchedReason::BlockReferenceAbsent,
                    NotEntered::Unresolved => NotSearchedReason::BlockReferenceUnresolved,
                    NotEntered::Undefined => NotSearchedReason::BlockUndefined,
                    NotEntered::Cycle => NotSearchedReason::BlockReferenceCycle,
                    NotEntered::TooDeep => NotSearchedReason::NestingTooDeep,
                    NotEntered::Tilted => NotSearchedReason::NonSimilarPlacement,
                    NotEntered::BudgetExhausted => NotSearchedReason::BlockReferenceBudgetExhausted,
                }));
                return false;
            }
        };
        let placed = own.then(t);
        let hides = usize::from(common.invisible);
        self.hidden_refs += hides;
        via.push(common.id);
        self.entities(&block.entities, &placed, via);
        via.pop();
        self.blocks.leave();
        self.hidden_refs -= hides;
        true
    }
}

/// Where each of `sizes` begins and the last ends: 0, then the running
/// sums.
fn edges(sizes: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut sum = 0.0;
    std::iter::once(0.0)
        .chain(sizes.map(|s| {
            sum += s;
            sum
        }))
        .collect()
}

/// The cell that shows `row`, `column`: itself, or -- when another cell's
/// span covers it -- that cell, by its first row and column.
fn merged_cell(grid: &TableGrid, row: usize, column: usize) -> (usize, usize) {
    if !grid.rows[row].cells.get(column).is_some_and(|c| c.covered) {
        return (row, column);
    }
    for r in (0..=row).rev() {
        for c in (0..=column).rev() {
            let Some(cell) = grid.rows[r].cells.get(c) else {
                continue;
            };
            let (down, across) = (cell.span_rows as usize, cell.span_columns as usize);
            if !cell.covered && r + down > row && c + across > column {
                return (r, c);
            }
        }
    }
    (row, column)
}

/// The space block each entity of the drawing's own spaces is in: its own
/// entities, and the attribute values of its block references, which the
/// model lists at the top level beside them.
pub(crate) fn spaces(db: &CadDatabase) -> BTreeMap<EntityId, &str> {
    let mut out = BTreeMap::new();
    for record in db.tables.block_records.values() {
        let upper = record.name.to_ascii_uppercase();
        if upper != "*MODEL_SPACE" && !upper.starts_with("*PAPER_SPACE") {
            continue;
        }
        for e in &record.entities {
            out.insert(e.common().id, record.name.as_str());
            if let Entity::Insert(insert) = e {
                for a in &insert.attribs {
                    out.insert(a.common.id, record.name.as_str());
                }
            }
        }
    }
    out
}

/// The entities at `point`, within `tolerance`: the drawing's own space,
/// and what its block references draw, placed where they are drawn.
///
/// The input is never modified.
pub fn hit_test(db: &CadDatabase, point: Point2D, tolerance: f64) -> HitTest {
    let mut search = Search {
        db,
        point,
        tolerance,
        hits: Vec::new(),
        enclosing: Vec::new(),
        unsupported: BTreeSet::new(),
        not_searched: Vec::new(),
        blocks: Walk::default(),
        hidden_refs: 0,
        spaces: spaces(db),
        table_cells: Vec::new(),
        unplaced_tables: Vec::new(),
    };
    search.entities(&db.entities, &Affine2::IDENTITY, &mut Vec::new());
    let Search {
        mut hits,
        mut enclosing,
        unsupported,
        mut not_searched,
        mut table_cells,
        unplaced_tables,
        ..
    } = search;
    // A table whose cells could not be placed matters where the point is at
    // it: the table itself, or something its block draws, is found there.
    let at: BTreeSet<EntityId> = hits
        .iter()
        .chain(&enclosing)
        .flat_map(|h| std::iter::once(h.id).chain(h.via.iter().copied()))
        .collect();
    not_searched.extend(unplaced_tables.into_iter().filter(|t| at.contains(&t.id)));
    table_cells.sort_by(|a, b| {
        (a.table, &a.via, a.row, a.column).cmp(&(b.table, &b.via, b.row, b.column))
    });
    hits.sort_by(|a, b| {
        a.distance
            .total_cmp(&b.distance)
            .then(a.id.cmp(&b.id))
            .then(a.via.cmp(&b.via))
    });
    enclosing.sort_by(|a, b| a.id.cmp(&b.id).then(a.via.cmp(&b.via)));
    not_searched.sort_by(|a, b| a.id.cmp(&b.id).then(a.via.cmp(&b.via)));
    HitTest {
        hits,
        enclosing,
        unsupported: unsupported.into_iter().collect(),
        not_searched,
        hits_total: None,
        table_cells,
    }
}

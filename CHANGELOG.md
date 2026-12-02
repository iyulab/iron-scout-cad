# Changelog

Notable changes to this project are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versioning follows
[Semantic Versioning](https://semver.org/). While the version is 0.x, a breaking change
bumps the minor version.

## [Unreleased]

## [0.17.0] - 2026-12-02

### Added

- `NotSearchedReason::BlockReferenceEmptyGrid`: a block reference whose grid has no cell places its block nowhere.
- `NotSearchedReason::BlockReferenceClipped`: a block reference clipped to a boundary is not searched (see the entry below).

- A block reference that is clipped to a boundary (`InsertEntity::clip`, applied) is no longer followed by any
  answer that follows references: the clip cuts the block's curves at its boundary and the pieces read here would
  be the whole block's, so a closed outline, an extent, a signature or a hit could be told that the drawing does
  not show. `contours` counts the reference under `INSERT_CLIPPED` in `not_read`; the extent's `not_measured` and
  the signature's `not_measured` count it under `INSERT_CLIPPED`; `hit_test` and `relate` name it in `not_searched`
  (`BlockReferenceClipped`). Each names it once, whatever the reference's grid. A clip that is switched off leaves the
  block whole and is read as before. **The same drawing gives a different answer**: a drawing with a clipped block
  no longer has its outlines, extent or signature from that block. Needs `uncad-model` 0.13.0 for `InsertEntity::clip`.

### Changed

- A block reference with a grid (a multiple insert, `InsertEntity::array`) is followed in every cell by each
  answer that follows references, not only by `contours`: the extent of a drawing reaches every cell and
  measures each cell's insertion point; the signature counts the block once for each cell; `hit_test` finds
  what each cell draws and takes each cell's insertion point for an anchor of the reference; `relate`
  relates what each cell draws. A reference that cannot be followed is named once however many cells it
  has, and a grid with no cell is named (`INSERT_EMPTY_GRID` in the extent's `not_measured` and the
  signature's, `BlockReferenceEmptyGrid` in `not_searched`). **The same drawing gives a different answer**:
  one with a multiple insert had its first placement only. Needs `uncad-model` 0.13.0 for `InsertEntity::array`.

- `contours` (and the contour totals of the summary) now follows block references: each instance of a
  block draws its lines, circles, arcs and polylines where the reference places them -- through nested
  references, with a mirror, and with a block's entity on layer `0` taking the layer of its reference. A
  group's `entities` names the model-space entity that draws a piece, so a reference owns the pieces its
  block draws, listed once however many layers they sit on. **The same drawing gives a different answer**:
  a drawing that draws with blocks now has the outlines its blocks draw in `loops`, `branched`, `open` and
  the lengths. A reference that cannot be placed exactly is left out and counted in `not_read` under the
  reason, in place of the single `INSERT` count it had: `INSERT_UNRESOLVED` (no such block),
  `INSERT_CYCLE`, `INSERT_TOO_DEEP` (inside 20 others), `INSERT_BUDGET_EXHAUSTED` (past ten million
  entities met inside expanded blocks), `INSERT_TILTED_PLANE` and `INSERT_NON_UNIFORM_SCALE` (a placement
  that scales the axes differently turns a circle into an ellipse). An entity a block marks invisible (a
  hidden state of a dynamic block) is not read and is counted as `INVISIBLE_IN_BLOCK`. `PIECE_LIMIT` now
  counts every piece met, kept or not, and bounds the memory a drawing of many instances can take. A
  reference with a grid (a multiple insert, `InsertEntity::array`) draws its block in every cell, the
  spacing turned with the reference and not scaled by it; cells on one spot are one placement, and a
  reference that cannot be followed is counted once however many cells it has (`INSERT_EMPTY_GRID` counts a
  grid with no cell). A block reference clipped to a boundary is not followed (see the entry above), and the
  model states no dynamic variation. Needs `uncad-model` 0.13.0 for `InsertEntity::array`.

- Built on `uncad-model` 0.13.0.

## [0.16.0] - 2026-11-05

### Added

- `coincident_ends(db, entity, anchor, join_gap_um)`: the other ends of the model space that sit within
  the join gap of one end of a line, an arc or a polyline, each with the entity, the anchor, the field
  path the editor writes it through (`start_point`, `end_point`, `vertices[i].point`), its position in
  the plan and in the entity's own coordinates, and whether a straight move of the asked end can carry
  it along. The end of an arc, and a polyline vertex that a curved segment leaves or reaches, are
  listed with `why_not: ARC_END` and are not moved by a straight move. The reading moves nothing and
  solves no constraint; entities it does not read (blocks, ellipses, splines, 3D polylines, tilted
  planes, an arc whose radius is not positive, an end whose number is not finite or too large) are
  counted in `not_read`. Ends join at the same slack `contours` uses, so the two readings agree at the gap.

### Changed

- **Breaking:** entity IDs are decimal strings in every answer and in the models read (`"id": "42"`, not
  a number), following `uncad-model`. A consumer that parsed an ID as a number reads it as text instead,
  and one that sends an ID back sends the same string.
- The shape signature and `contours` now read lines, circles, arcs and polylines through one
  extraction of the pieces they draw, where each used to read the entities itself. Results are
  unchanged for drawings whose entities are well-formed. Where an entity is malformed two things
  differ: an arc with equal angles on a tilted plane is counted as `ARC_SWEEP_UNDEFINED` by
  `contours` (it was `TILTED_PLANE`), and the signature no longer adds a piece for an arc whose
  radius is not a positive number (a circle of zero radius likewise adds no piece, which can shift the
  piece-count overflow flags of a drawing that sits at the limit).
- The end of a piece and the coordinate guard for placing one are computed in one place for the shape
  signature and `contours`; results are unchanged.

- Built on `uncad-model` 0.12.0.

## [0.15.0] - 2026-11-02

### Added

- `contours(db, join_gap_um)`: which outlines of the model space close. The straight and circular pieces
  (lines, arcs, each segment of a polyline, circles) are grouped by where their ends meet -- two ends within the
  gap are joined -- and each group is a `Loop` (every end has one partner), `Branched` (every end has a partner
  and some have several, as a side drawn twice) or `Open`. A group lists its entities, pieces, length in
  millimetres and layers; an open group lists its free ends with `nearest_gap_mm`, the distance to the nearest
  end of another piece, so a caller that wants a wider gap sees how much wider. Nothing is said about what an
  outline is for. `None` when the drawing states no unit; blocks, ellipses, splines and 3D polylines are not
  read and are counted by name in `not_read`. An arc whose own ends meet (drawn from 0 to 360 degrees) closes
  on itself as a circle does; a piece shorter than the gap whose ends meet (a repeated vertex) is left out and
  counted (`DEGENERATE`); two pieces drawn on top of each other are a side drawn twice (`Branched`), not a
  loop. Each group's length is also given by layer (`length_mm_by_layer`), and the totals add the pieces of
  each layer. A piece with a coordinate that is not finite or is too large, or a radius that is not positive,
  is counted (`UNPLACEABLE`). The answer does not depend on the order the file lists its entities in. Past a
  bound on pieces or on ends crowded at one point no group is told and `not_read` says so (`PIECE_LIMIT`,
  `PARTNER_BUDGET`).
- `Summary::contour_totals` (`ContourTotals`): the same at the signature's join gap in a size that does not grow
  with the drawing -- the counts, the free ends, the lengths by layer and the length that closes.

- `DimensionSummary::value` (`DimensionValue`): what a linear dimension requires, in one place instead of six.
  `nominal` is the number the drawing requires in the unit its label shows -- a number the text types
  (`Typed`), else the stored measurement (`Measured`; the text is the placeholder `<>` or says nothing about
  the value); `length_mm` is the length the dimension measures in millimetres, from the stored measurement,
  the style's length factor and the drawing's unit; `count` is a count written in front (`4X `, `4-`, `3X `;
  at least 2); `tolerance` is what a tolerance written in the text is, by where it stands -- `Limits` (a stack
  that is the whole text), `Deviation` (a stack after the value), `Symmetric` (`±` after the value or `<>`).
  What is not turned into a field is named in `unknown` -- a fit (`H7`, `g6`), a thread or a chamfer, a
  tolerance whose numbers cannot be read, a tolerance the style shows that the text does not write, a length
  whose unit or factor is not known -- and the value reads nothing it cannot read: a wrong nominal value is
  worse than none. A text that holds two numbers (`50-0.1`, `25 - 30`, `1 250`, `50 x 80`), a character code
  the font defines, a fraction (`25{\S1/2;}`) or a `2x45°` chamfer gives no nominal value and no count, and
  a tolerance written in running text (`50+0.1-0.05`) or beside a second one is named, not taken. A
  dimension of no stated kind (its stored number may be an angle), a stored number that is not finite and a
  length-factor override that is not a number give no length (`KindUnknown`, `MeasurementNotStored`,
  `FactorUnknown`). Angular dimensions have no value. New types: `DimensionValue`, `ValueSource`,
  `DimensionCount`, `ToleranceRole`, `ValueUnknown`.
- The stored measurement is the number the label shows -- the style's length factor is already in it. A drawing
  in inches whose style draws millimetres stores 3048 for points 120 apart; `length_mm` divides the factor out
  before applying the unit, so `3048` under a factor of 25.4 and `3.048` under 0.0254 are the same length.

- `DimensionSummary::ordinate_axis` (the coordinate an ordinate dimension measures from its datum) and
  `DimensionSummary::rotation` (the angle a rotated linear dimension is measured along, radians) carry what the
  model holds, so a listing no longer needs the detailed view to tell an x ordinate from a y one. Each is absent
  where the group means nothing -- `rotation` only on a rotated linear dimension.
- `DimensionSummary::space` names the space a dimension is drawn in, as `TextRef::space` and `TableSummary::space`
  do (`None`, and left out of the serialized answer, when no space record lists the dimension): its points and
  its text's middle are only places on a picture of that space.
- `Summary::without(&[Part])` leaves a part out of a summary -- `Part::Signature` is the shape signature, the
  largest part for a drawing with many views -- and `Summary::omitted` names the parts left out, so a part
  that is not there is never read as one that is empty. A summary has none left out unless it is projected.
- The shape signature counts how a view's pieces are joined (`signature_version` 3, layer 3). Each view
  has `wl`: its lines, arcs, polyline segments and circles are the nodes of a graph whose edges join two
  pieces with an end of one within 100 micrometres of an end of the other, and for round 0, 1 and 2 of
  Weisfeiler--Lehman refinement `wl.rounds` counts how many pieces carry each readable label -- a piece's
  kind and size bin, then with how it meets its neighbours (`smooth` within 1 degree of a straight
  continuation, `orthogonal`, `other`). `wl` is `None` with `wl_note` `"too_large"` for a view of more than
  `MAX_NODES` pieces and `"too_dense"` for one with more than `MAX_EDGES` edges (every view of a drawing
  with more than `MAX_TOTAL_PIECES` pieces is `"too_large"`); an end with a non-finite or absurdly large
  coordinate joins nothing; a round keeps its `MAX_KEYS` most frequent labels and says when it cut. The
  parameters are stated in `Signature::wl_params`. The counts do not change when a view is turned, moved or
  mirrored, or when the entities are reordered; scaling it changes them. A line drawn as two pieces is
  counted as two (pieces are not merged), and ellipses and splines are not nodes.
- `labelled_texts` reads the layout ISO 7200 draws its fields in: a field's name a small text at the top
  left of the field and its value a larger text beneath it in the same column. Such a pair has
  `LabelledText::direction` `Below` (`LabelDirection`; the row pairs it always had are `Right`, the default
  for a pair written before the field existed). A value that goes on over several lines lists the later
  lines in `LabelledText::continued_by`. The rule: the name is a left-justified, unturned text on the
  world's plane; the value starts at most 1.8 of its heights beneath it and at most 0.15 of its heights
  off its left edge; the name is at most 0.8 of the value's height (texts of one height are never paired
  this way); no other text sits in that column between them. Equally near candidates are all listed.
  A text in such a pair, or a later line of its value, is left out of the row rule. A value whose later lines
  cannot be told (two equally near) is not listed, and a column that goes on over more than three lines is
  a list and left to the row rule.
- `DimensionSummary::text_gap` (DIMGAP in force for the dimension -- its style's, or its own override;
  negative when the text is drawn in a box) and `DimensionSummary::role`, the `DimensionRole` the file
  states: `Basic` for boxed text (a basic dimension is written that way) and `Reference` for a text
  wholly in parentheses that is not boxed. A dimension that states neither mark, both, whose text is
  suppressed, or whose gap is not known has no role: nothing is guessed. Needs `uncad-model` with `DimStyleRecord::text_gap`.

- `DimensionSummary::block`: the anonymous block that draws the dimension, as the file names it
  (the same fact `TableSummary::block` states for a table). A consumer that folds what a dimension
  draws into the dimension, or tells it from the rest of the drawing, no longer has to guess the name.
- `DrawingUnits::to_mm`: how many millimetres one of the drawing's units is, from the same table that
  names the unit (`1.0` for `mm`, `25.4` for `in`); absent for `du`, where no unit is stated.

### Changed

- **Breaking:** `Summary::signature` is `Option<Signature>`: `None` only when the summary was projected
  without it (`Summary::without`); `summarize` always gives `Some`. On the wire the field is absent then.
- `SIGNATURE_VERSION` is 3 (a signature of version 2 is not comparable with it).
- A title block drawn with names above values no longer yields false row pairs: a name used to be paired with
  the name beside it, and a value with the value beside it, and the value under a name was not found. The
  pairs for such a drawing now are the ones beneath. Row pairs of drawings that do not use the layout are
  unchanged.
- `Summary::labelled` never answers `Unique` for a value that continues over further lines (`continued_by`
  is not empty): its first line alone would read as the whole value, so it comes back listed in `Ambiguous`.
  Read those pairs from `labelled_texts`.
- The row rule no longer skips over a text that belongs to a pair beneath: when the nearest text to the right
  of a name is part of such a pair, the name has no value on its row.
- `DrawingUnits` no longer implements `Eq` (it now holds an `f64`).

- Built on `uncad-model` 0.11.0.

### Fixed

- `labelled_texts` pairs the loose texts of each space on their own. A sheet's coordinates are its own, so a text drawn on a layout sheet at the spot a model-space name has a value under (or beside) was read as that name's value; a name and a value in different spaces are no longer a pair. A text that no space record lists is taken as model space's.

## [0.14.0] - 2026-10-30

### Added

- The shape signature separates the views a sheet holds (`signature_version` 2). `views` lists them,
  largest box first and at most `MAX_VIEWS` (8; `views_truncated` counts the rest), each with its
  box size in micrometres (`bbox_um`), the geometry it holds by type (`entities`), its circle
  diameters (`circle_diameters_um`), the share of its box the circles cover (`hole_ratio_ppm`) and
  the second moments of the outline its lines and arcs draw (`outline_moments`: each point weighted
  by length, about the centre of the view's box and over its size, times 10^6 -- shapes that are
  alike give alike integers whatever their size; `None` when the view has no line or arc).
  Two top-level entities belong to one view when their boxes lie within `view_gap_um` (5 mm) of each
  other on both axes, directly or through others; a view is described by its size, never its place,
  so moving a view on the sheet changes nothing. `views` is `None` when the header states no unit
  or the drawing holds more than `MAX_ITEMS` (30 000) items (`not_measured` then says
  `VIEW_ITEMS_OVER_LIMIT`).
- `sheet_match` reports a top-level closed polyline of four sides along the axes whose box is the
  drawing space of an A-series sheet (ISO 216 sizes, landscape or portrait, with 10 mm on every
  side or 20 mm on the left and 10 mm elsewhere, at a scale of ISO 5455's preferred series): its
  size, every sheet, margin and scale under which it fits, and how many items lie outside it. It is
  a fact about sizes, not a judgement that the polyline is a frame. When one is found, only the
  items inside it form views; a frame drawn with line segments is not found and its sides form a
  view of their own.

### Changed

- `SIGNATURE_VERSION` is 2. Every layer 1 component is unchanged; a signature carries the new
  fields `views`, `views_truncated`, `view_gap_um` and `sheet_match` besides them.
- `not_measured` names `OUTLINE_UNPLACED` for a line or an arc that sits on a plane no 2D placement carries to
  the world's plan: it counts in layer 1 but weighs nothing in a view's outline moments.

## [0.13.0] - 2026-10-30

### Added

- Each table in the summary names the space it is drawn in (`space`, as a hit names it), like the texts
  do -- the point it is inserted at is only a place on a picture of that space.

### Changed

- Built on `uncad-model` 0.10.0.

## [0.12.0] - 2026-10-22

### Added

- The summary says where each text it lists starts and in which space: `start_point` (DXF 10, in world
  coordinates) and `space` on every attribute value, on both sides of every label-value pair and on
  each unplaced text -- the point to show a reader where a value came from. A text on a plane tilted
  out of the world's has no `start_point`, since no 2D position places it exactly.

## [0.11.0] - 2026-10-20

### Added

- `relate(&db, tolerance)`, a third read-only verb: for every dimension, the points it is built on
  that are points of the geometry it measures (`PointRole` -- which ones depends on the dimension's
  kind; none when the kind is not stated), and for each point every entity of the same space it is
  related to -- `AT_POINT` with the `Anchor` the format defines (a line's end, a centre, a vertex, a
  corner, ...) or `ON_CURVE` (a line, an arc, a circle or a polyline segment), with the distance and
  the chain of block references the entity was reached through. Dimensions drawn by block
  references are listed too. A block reference's insertion point is not an anchor. The answer states
  the tolerance (the caller's, or a millionth of the larger side of the box around the defined
  points), the blocks standing for other drawings that the drawing places, the entity types whose
  geometry the model does not know, and what could not be searched. A tolerance that is not a
  positive finite number is refused (`InvalidTolerance`).
  `Relate::of_dimension(id)` keeps one dimension and what the answer says about the drawing.

## [0.10.0] - 2026-10-07

### Added

- `BlockSummary::external_reference`: a block that states it is an external reference says which
  drawing it stands for (its path as written, and whether it is an overlay). That drawing's content
  is not in the file, so the block's `entity_count` counts only what was bound or cached into it.

### Changed

- Built on `uncad-model` 0.9.0.

## [0.9.0] - 2026-10-07

### Changed

- Built on `uncad-model` 0.8.0.

## [0.8.0] - 2026-10-07

### Changed

- Built on `uncad-model` 0.7.0.

## [0.7.0] - 2026-10-07

### Added

- `HitTest::table_cells`: for each table (ACAD_TABLE) whose grid holds the point -- in a space, or
  drawn by a block reference -- the row and column of the cell holding it (`TableCellHit`, with the
  chain of references it was reached through and its space), counted from the table's first row
  in the way its rows run and from its left column. A merged cell is named by its first row and
  column; a point on the edge between cells names each. A table whose grid or flow is not known is
  listed in `not_searched` with the new reason `NotSearchedReason::TableCellsUnknown` when the point
  is at it.
- `NotSearchedReason::BlockReferenceCycle`: a block reference that draws a block already being
  searched -- one that draws itself.

### Changed

- A block that draws itself is searched once, where the outer reference puts it, and the inner
  reference is reported as `BlockReferenceCycle` -- before, the search followed it again down to
  the depth limit, finding the same entities once per level. The hit test, the signature and the
  extents now decide in one place whether a block reference is followed.
- A space's extent (`Summary::extents`) and a selection's per-entity bounds (`select`) now take in
  what a block reference draws: the entities of its block, placed where the reference puts them
  (nested references compose), beside its insertion point. A table (ACAD_TABLE) is measured by its
  block the same way, and a dimension by its block of lines, arrows and text. Arcs, circles,
  ellipses and polyline arc segments are measured exactly under any placement -- turned, mirrored,
  or scaled differently along each axis. `bounded_by` still names the top-level entity, so a side
  set by something inside a block names the reference that draws it.
- An ordinate dimension's definition point (DXF 10) is no longer measured: it is the datum the
  dimension measures from, not a point it draws.
- `not_measured` also names entity types inside expanded blocks that give no point, and a block
  reference whose block could not be measured, by its type and the reason (`INSERT_UNRESOLVED`,
  `_CYCLE`, `_TOO_DEEP`, `_BUDGET_EXHAUSTED`, `_TILTED`); its insertion point is still measured.

- Built on `uncad-model` 0.6.0.

## [0.6.0] - 2026-10-05

### Added

- `Summary::tables`: every table (ACAD_TABLE) of the drawing's own spaces, by reference ID -- where
  it is inserted, the block that draws it, and its cells (`TableCells`: the row and column counts
  and every cell with text, by row and column, as written and as plain text, with its span).
  `cells` is `None` when the drawing's reader did not read the table's cells, so a table whose
  contents are unknown does not read as an empty one. Absent from the JSON when the drawing has no
  table.

### Changed

- `hit_test` searches a table as the block reference it is: the table is found at its insertion
  point, and what its block draws -- the lines and texts of its cells -- is hit through it (`via`
  names the table), placed as the table places it. A table is no longer listed as `unsupported`;
  one naming a block the drawing lacks is listed in `not_searched` with its reason.

- Built on `uncad-model` 0.5.0 (a table's grid).

## [0.5.0] - 2026-10-04

### Added

- A MULTILEADER is found at what it points out: its text's or block's location is an anchor, as an
  MTEXT's insertion point is, and a point nearer it than the leader lines meets the multileader
  there -- also when its lines are a curve the file does not define, which is not searched. The
  location counts in the drawing's extent.
- `Summary::drawing_ids` (`DrawingIds`): the header's `$FINGERPRINTGUID` and `$VERSIONGUID`
  as stated, each absent when not stated -- to ask whether two files are one drawing before
  comparing them. The fingerprint is kept by copies and by drawings made from one template: it
  says where a drawing came from, not which drawing it is.
- `Summary::signature` and `signature(&db)`: the drawing's shape signature -- what model space
  draws, block references expanded (those carrying attributes left out and named), counted into
  integers: geometry by type, circle diameters in micrometres, line lengths and arc radii in
  power-of-two millimetre bins, dimensions by kind, where dimensions state a tolerance, and what
  was not measured. Length components are absent when the header states no unit. The
  quantization is versioned (`signature_version` 1). Expansion is bounded: a reference nested
  inside 20 others (`INSERT_TOO_DEEP`), or whose block would take the walk past ten million
  entities met inside expanded blocks (`INSERT_BUDGET_EXHAUSTED`), is not followed and is counted
  as not measured.

### Changed

- The hit test's budget for following block references counts the entities met inside the
  blocks it expands (ten million in one call) instead of the references followed (a million): a
  block of many entities placed many times no longer runs unbounded. A block that does not fit
  in what is left is not entered (`BLOCK_REFERENCE_BUDGET_EXHAUSTED`); a reference whose
  placement is not measured no longer spends the budget.
- A MULTILEADER whose lines are a spline, or of a type the model does not know, is not
  searched (`CURVE_UNDEFINED`), as a LEADER's spline path already was. Lines of no type are not
  measured and not part of the extent; the doglegs still are.
- A layout's overall viewport -- the sheet as paper space shows it, not something drawn on it --
  is neither hit nor enclosing in a hit test, and is not listed as unsearched: as a closed frame
  it enclosed every point of the sheet. The other viewports are searched as before.
- Built on `uncad-model` 0.4.0 (a multileader's line type and content; the header's drawing
  identifiers).

## [0.4.0] - 2026-10-02

### Added

- `Summary::units`: the unit the drawing's header states, as a `DrawingUnits` (the
  `$INSUNITS` code and the name the DXF reference gives it, `"du"` for unitless or an
  undefined code); `None` -- `null` in JSON, always present -- when the header states none.
  Needs `uncad-model`'s `CadDatabase::header`.

### Changed

- Built on `uncad-model` 0.3.0 (its lower bound was 0.2.1): a multileader is pointed at
  along the lines its leader roots draw, and a summary reads the drawing's `header`.

## [0.3.0] - 2026-10-01

### Added

- `Selection`, `select` and `summarize_with`: a summary can carry the entities picked by
  type, layer, a window they reach into (crossing), space or reference ID -- each with its
  layer, space and box (the points the extents are measured by) and, with `with_detail`,
  its model record. `total` counts every entity kept; `limit` keeps the first by reference
  ID. An entity this crate takes no point from has no box, is left out of a window
  selection, and its type is named in `not_measured`. `Summary` gains `selection`, absent
  unless asked for.
- `SpaceExtent::bounded_by` names the entity that sets each side of the space's box (the
  lowest reference ID on a tie), so one stray entity far from the rest is told apart from the
  drawing's own extent. The box itself is unchanged: every entity measured still counts.
- `HitTest::limited(n)` keeps the `n` nearest hits; `HitTest` gains `hits_total`, present
  when hits were left out.
- `hit_test` measures more of what a drawing shows in plan, where it was listed in
  `unsupported` before: a RAY from its base point one way and an XLINE both ways (one that runs
  straight up is its base point), a 3D polyline seen from above, a viewport's frame on its
  sheet, a raster image's frame -- or its clip boundary, when clipping is on and keeps what is
  inside -- a light's position, and a REGION, 3DSOLID, polyface or polygon mesh whose edges all
  lie at one height. A closed frame encloses the points inside it. A body with depth, and an
  image with no size, stay in `unsupported`.
- `hit_test` measures a HATCH by its boundary paths, in the hatch's own plane: straight and
  bulged segments and arc edges exactly, elliptical and spline edges through chords (with
  `within`), and the area the paths bound -- islands alternating -- encloses the points inside
  it. A hatch on a tilted plane is `NON_SIMILAR_PLACEMENT`; one with a spline edge the file does
  not define, or a rational one, is `CURVE_UNDEFINED` or `CURVE_BOUND_UNKNOWN`.
- `hit_test` measures an MLINE by its lines: its style's offsets, at the MLINE's scale, from
  the centerline along each vertex's miter direction. `NotSearchedReason` gains
  `STYLE_UNDEFINED`, for an MLINE whose style is not in the drawing or whose scale is not
  known.
- A space's extent, and a window selection, take the same points as the hit test for the types
  it now measures: a hatch's boundary (the reach of its arcs and ellipses, a spline edge's
  control points), an MLINE's lines, a raster image's frame, a light's position, a 3D
  polyline's vertices and a body's edges when they lie at one height -- so what can be pointed
  at can also be found by where it is. A RAY or XLINE still has no box: it has no end.
- `DimensionSummary::length_factor`: the DIMLFAC in force for the dimension -- its style's, or
  its own override -- the factor its drawing distance is multiplied by for the measurement it
  shows. Absent when the style is not in the drawing or the dimension's overrides were not
  read.

### Changed

- The hit test's budget for following block references counts the entities met inside the
  blocks it expands (ten million in one call) instead of the references followed (a million): a
  block of many entities placed many times no longer runs unbounded. A block that does not fit
  in what is left is not entered (`BLOCK_REFERENCE_BUDGET_EXHAUSTED`); a reference whose
  placement is not measured no longer spends the budget.
- A MULTILEADER is pointed at, and boxed, where it is drawn: its lines on to their root's last
  leader line point, and its doglegs (`uncad-model`'s `MultiLeaderEntity::drawn_lines` and
  `doglegs`). A multileader whose lines were a single vertex each was `NO_GEOMETRY`.
- `HitTest::unsupported` names only types this crate does not measure. An entity of a type it
  does measure, but that the model gives nothing to measure -- a polyline with fewer than two
  vertices, a multileader whose every line is a single point, a body with no readable edge, a
  hatch with no boundary segment, an image frame that encloses nothing -- is listed in
  `not_searched` with the new reason `NO_GEOMETRY`, instead of its type in `unsupported`. A
  LEADER that does not say whether its path is straight or a spline is `CURVE_UNDEFINED`,
  like a spline one.

## [0.2.0] - 2026-09-29

### Changed

- **Breaking:** The result types (`Summary`, `HitTest`, `Hit`, `NotSearched`, `SpaceExtent`,
  `LayerSummary`, `BlockSummary`, `AttributeValue`, `TextRef`, `DimensionSummary`,
  `LabelledText`) and `NotSearchedReason` are `#[non_exhaustive]`: they are built by this crate
  and read by callers, so a field or reason added later is not a breaking change. Struct
  literals and exhaustive matches outside the crate no longer compile; read the fields, and
  add a wildcard arm.
- **Breaking:** `Summary::attribute` and `Summary::labelled` match and return plain text
  (see `plain_text`), not the string with its control codes: pass `Ø50` rather than
  `%%c50`, and expect the sign back. The text as written stays in `value` and `text`.
- **Breaking:** `Hit` gains `invisible`, `space` and `within`; `NotSearched` gains `space`;
  `TextRef` and `AttributeValue` gain `plain`; `Summary` gains `unplaced_texts`,
  `dimensions` and `extents`. Struct literals must set them; in JSON they are new keys.
- **Breaking:** `NotSearchedReason` gains `CurveUndefined` and `CurveBoundUnknown`; an
  exhaustive `match` needs arms for them.
- Built on the current `uncad-model` API, whose polyline vertex carries a point and a bulge.

### Added

- `Summary::unresolved_inserts` (`UnresolvedInsert`): every top-level block reference whose
  block the drawing does not hold -- a name the file never defines, or none -- with what it
  points at. Such a reference draws nothing and no `BlockSummary` counts it; it used to show
  only in `by_type`. Absent from the JSON form when empty.

- `Summary::tolerance_frames` lists every feature control frame (TOLERANCE, as
  `ToleranceFrame`) with its text as written, that text with its MTEXT codes read, its
  insertion point and its style. What its symbols and cells mean is not read.
- A dimension in the summary carries what is stated about its tolerances, each source as it
  is and none chosen over another: `style_tolerance` (its style's DIMTOL, DIMLIM, DIMTP, DIMTM
  and DIMTDEC, as `StyleTolerance`), `tolerance_overrides` (its own overrides of those
  variables; `null` when the reader did not read its overrides) and `text_stacks` (the
  `\S…;` stacks its literal text writes, as `TextStack`).
- `hit_test` finds dimensions (what their block draws, the middle of their text, the point
  they were built on), MTEXT and TOLERANCE (at their insertion point), SOLID, TRACE and
  WIPEOUT (along their outline, enclosing what lies inside), 3DFACE, LEADER and MULTILEADER.
- Ellipses and splines are hit-tested through chords of the curve; such a hit carries
  `within`, a bound on how far the curve can be from the chords. A curve the file does not
  define is listed as `CURVE_UNDEFINED`, a rational spline as `CURVE_BOUND_UNKNOWN`.
- A polyline's arc segments are measured along their arcs, and a closed polyline's inside
  includes or cuts away each arc's cap.
- Every hit, and every entity not searched, names the `space` it is in: model space or a
  paper-space sheet.
- `Hit::invisible` marks an entity the drawing hides, itself or through a hidden block
  reference. The entity is still reported.
- `Summary::dimensions` lists each dimension as the file states it: kind, recorded
  measurement, the text it shows, where that text sits and its style. Nothing is recomputed.
- `Summary::extents` gives, for each space, the box around the points entities are measured
  by (`SpaceExtent`, `Bounds`), and names the entity types it took no point from.
- `Summary::unplaced_texts` lists loose texts on a plane tilted out of the world's, which
  cannot be paired in plan, so a missing label is never silently absent.
- `plain_text` reads a TEXT or ATTRIB without its control codes: `%%d`, `%%p` and `%%c` as
  their signs, underline and overline switches dropped, `%%nnn` kept as written.

### Fixed

- A dimension's `plain` text reads its MTEXT codes: `\S+0.1^-0.05;` reads `+0.1/-0.05` and
  `\P` a space, where the codes were kept as written.
- An ARC whose start and end angles are equal is no longer taken for the whole circle. The
  format does not say whether such an arc is the whole circle or nothing, so it is left out of
  the extent (`not_measured`) and a point on its circle is answered with `CURVE_UNDEFINED`.
  Arc and ellipse sweeps and an ellipse's turning points now come from `uncad-model`, the same
  arithmetic every consumer of the model uses.
- A circle, arc or polyline written in its own plane is measured where it is drawn: a mirror
  copy through the model's coordinate system, and one on a tilted plane is listed as not
  searched rather than measured where it is not drawn.
- What a block reference draws is placed with the block's base point on the insertion point;
  a mirrored reference is searched where it is drawn, a tilted one listed as not searched.
- A text in a mirror copy's plane is pointed at and paired where it is drawn; aligned and fit
  text is measured to its alignment point or the baseline, not only to its start point.

## [0.1.0] - 2026-09-22

Initial release. Two read-only verbs over an [uncad-model](https://github.com/iyulab/uncad-model)
drawing. `summarize` gives entity counts by type, layers and block definitions with how much
sits on each, every attribute value a block reference carries, and loose text pairs that read
as label and value; `Summary::attribute` and `Summary::labelled` answer with exactly one value,
none, or several listed. `hit_test` returns every entity whose geometry passes within a
tolerance of a point, nearest first, the closed entities that enclose it, the entity types it
cannot hit-test yet, and whatever it could not search with the reason; block references are
followed where they are drawn. The same drawing gives the same output, byte for byte.

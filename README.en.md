# CNC Generator 1.0.1

[Version 1 guide in Traditional Chinese](docs/V1.md) covers machining options, motion checks, section views, load and positioning estimates, supplier costs, configuration search, A3/A4 drawings and Inventor export. Select 正式出圖 to require a full stroke scan including overtravel. Existing output folders get a new revision for each export.

[繁體中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

> The program's interface and output documents are in Traditional Chinese. This page gives the on-screen Chinese label in parentheses where you need it.

Choose the base, guides, drive and motor position, and the program generates the complete mechanism: 3D model, bill of materials (BOM), machining drawings and design calculation report. Switch between three pages at the top: **single-axis actuator** (單軸致動器), **two-axis stage** (雙軸平台) and **three-axis stage** (三軸平台).

## What's new in 1.0.1

The 3D preview keeps its width when you switch covers or play through the stroke. Long part names and specifications wrap in the right panel. Scroll down past the calculations and warnings to see the bill of materials.

![Both U-shaped covers and scissor linkages enabled in a 1024 × 650 window](docs/window_cover_preview.png)

Open the [U-shaped cover example](docs/範例/護罩_雙端ㄇ型與剪刀機構.json) with 開啟參數… to try it. The 300 mm usable stroke, two 10 mm margins and two 120 mm compressed covers add up to **560 mm of mechanical travel**.

Tools such as the [parts tree](docs/window_parts_tree.png) and section view (剖面與量測) open over the left panel to keep the model and playback controls visible. Drag the window to move it or click the same toolbar button again to close it.

![The section tool on the left and an X section through the carriage in the center](docs/window_v1_section.png)

## Getting started

Run `cnc-gen-gui.exe` directly on Windows. To build from source, run `cargo build --locked --release` from the project root, then open `target\release\cnc-gen-gui.exe`.

| Single axis | Two axes | Long shaft coupling | Three axes |
| --- | --- | --- | --- |
| [![Single axis](docs/window.png)](docs/window.png) | [![Two axes](docs/window_h.png)](docs/window_h.png) | [![Long shaft](docs/window_link.png)](docs/window_link.png) | [![Three axes](docs/window_xyz.png)](docs/window_xyz.png) |

## Two-axis stage

| Item | Options |
|---|---|
| Cross type | The Y axis sits across the carriage of a single X axis |
| H type | Two X axes support both ends of the Y axis (the beam), with X1 in front and X2 behind |
| Coupling for the H type | Two motors (**must be synchronized**), a long belt or a long shaft, see below |
| Flat / on its side | Chosen separately for X1, X2 and Y (X1 and X2 match when they are coupled). On its side means the whole axis is turned 90° about its travel direction so that the carriage faces sideways; travel remains horizontal |
| Motor on the left / right | Chosen separately for each axis; front end / rear end for the Y axis |
| Motor lying down / upright | Chosen separately for each axis. Only belt drives can have an upright motor; with a screw, the motor always lies along the screw |
| Raising | When one of X1 and X2 is flat and the other is on its side, the lower one must be raised: **raise the base** (底板墊高, risers under the base) or **raise the carriage** (滑座墊高, spacer blocks on the carriage; above 42 mm these become a base plate with two side plates) |
| Material of connecting parts | Chosen together for connecting plates, upright plates, gussets, feet and risers |
| Other | Leg spacing and connecting plate thickness (both can be automatic), and the distance from the load's center of gravity to the carriage surface |

The X axis is at the bottom and points right (+X). The Y axis is on top and points to the rear (+Y). X and Y have separate settings for travel, base, guides, drive, motor and limit switches, with the same options as the single-axis page. X1 and X2 can differ only in orientation and motor position. The program automatically adds connecting plates, upright plates, gussets, spacer blocks, and the feet needed by an X axis on its side (their base plates have Ø9 holes for bolting to the machine). A flat X axis is fixed through the mounting holes or slots of its own base.

When the Y motor sits below or behind the base, the joint makes room for it automatically: the H type reduces the leg spacing, and the cross type offsets the Y axis slightly.

With "raise the base", if the X axis belt motor stands higher than the carriage and blocks the Y axis, spacers are still added on the carriage to clear it.

![One axis flat, one on its side, carriage raised](docs/h_mixed.png)

### Coupling for the H type

| Method | How it works | X axis drive |
|---|---|---|
| Two motors | One on each X axis, synchronized by the controller | Screw, belt |
| Long belt | One motor. Each X axis has a coupling pulley, joined by a long endless belt with an adjustable tensioner | Screw (pulley at the tail end, opposite the motor), belt (pulley next to the motor, which must be directly coupled) |
| Long shaft | One motor. Two couplings join the long shaft to the pulley shafts on each side, using the same coupling type as the X motor | Belt only. A screw is perpendicular to the long shaft and would need bevel gears, which are not implemented |

- When the axes are coupled and X is belt driven, the program decides the belt orientation, and the pulleys always have their own shafts and bearings.
- A long belt must have a whole number of teeth, so the leg spacing is adjusted by a few tenths of a millimeter. In automatic mode, standard closed-loop belts are preferred. If none has a suitable length, the belt is marked as a custom spliced loop (訂製接合環形) and its allowable tension is halved.
- In automatic mode, the long shaft gets the smallest diameter with a high enough critical speed and a torsional lag of no more than 0.1 mm (8–30 mm, limited by the coupling bore).
- When belt-driven X axes are on their sides and coupled, both face the same way instead of being mirrored. Otherwise the two carriages would move in opposite directions.

When the two X axes of the H type have the same settings, are both on their sides and are not coupled by a belt, they are mirror images of each other. In part names, "X1" is the front axis and "X2" the rear one. Parts named only "X" are shared by both.

## Three-axis stage

![Four arrangements](docs/xyz_types.png)

| Arrangement | What moves | Frame |
|---|---|---|
| Z carried by Y | X carries Y and Y carries Z; the workpiece stays still. The lower part can be the cross type or the H type | Not needed |
| Z separate from XY | The XY stage moves the workpiece; Z is fixed above it | Columns and a beam |
| X separate, YZ together | X moves the workpiece on its own in front. Y moves back and forth behind X and carries Z on a triangular bracket | Entirely behind X without spanning it: the Y base stands on columns, or is not raised |
| Y separate, XZ together (gantry) | Y moves the workpiece on its own. X is fixed on raised columns and carries Z | Columns, with the X axis base itself as the beam |

- **Frame**: gantry (two columns) or single-column cantilever (choose the side). With X separate, choose front and rear columns, a single column, or **not raised**. European or Japanese aluminum extrusions, with selectable profile sizes. Foot plates (M8 counterbored holes for bolting to the machine), corner plates and mounting plates are included.
- **Extra column height**: how much taller the columns are than the minimum. In automatic mode, 50 mm is left for the workpiece under the fixed part of the Z axis, plus whatever extra height is needed.
- **Clearance below Z**: the height of the lower edge of the Z carriage at its lowest point. If you enter a value, it determines the column height. It is measured from the machine surface when Z is carried by Y, and from the carriage surface of the axis below in the other arrangements. If the value is too small, the program tells you the minimum.
- **Direction the Z carriage faces**: when the axis carrying Z is flat, choose left or right (front or rear when X and Z move together). It always faces forward when X is separate. When the carrying axis is on its side, Z faces the same way as that axis's carriage.
- **Triangular Z bracket** (X separate): a vertical beam behind Z, a horizontal beam on the Y carriage, and a diagonal brace on each side from the top of the vertical beam to the tail of the horizontal beam, with additional corner plates on both sides of the corner. The vertical beam extends upward until the braces are steep enough (at most 120 mm above the Z base). The braces can be omitted. If they do not fit, the notes say so.
- **Y not raised** (X separate): the Y base bolts directly to the machine surface and the horizontal beam follows the Y carriage at a low level. There can be no motor under the base. With Y fully forward, the bracket reaches over the X carriage with little clearance, and the notes state how far back the rear edge of the workpiece may extend. For workpieces that are both tall and wide, use columns instead.
- **X separate**: Y can only be flat. The triangular bracket uses the same extrusion series as the frame. When raised, a longer Y travel needs a longer horizontal beam. A plate-type Y base would be bent by the bracket, so choosing this arrangement in the window automatically replaces the plate with a European 40 extrusion. You can change it back.
- In the last three arrangements, the center of gravity of the Z load is aligned with the center of the workpiece carriage. If the axis carrying Z is too short for the columns to fit, its base is lengthened automatically and the notes state by how much.
- To change the travel, screw, motor, guides and limit switches of the Z axis, select "Z axis" (Z 軸) under "Axis settings" (單軸設定). The options are the same as on the single-axis page. Gravity pulls Z down, so use a self-locking screw or a motor with a brake; the checks remind you of this.

![X separate: YZ at the rear](docs/xyz_behind.png)

## Options for a single axis

| Item | Options |
|---|---|
| Base | Plate (thickness, width) or aluminum extrusion (7 European and 5 Japanese series, 1–2 pieces), see below |
| Material | Chosen separately for the base plate, the carriage and the other plates, see below |
| Guides | Linear rails MGN9H/12H/15H and HGH15/20/25CA; round shafts Ø6/8/10/12/13/16/20/25/30 (fixed at both ends). Ø16/20/25/30 can also be supported along their full length (on a plate base only) |
| Number of blocks | 1–8 per rail (2–16 on both rails), evenly spaced; the carriage and base grow to match |
| Screw | T8 trapezoidal (lead 2/4/8); Tr trapezoidal with bronze flange nut Tr10×2/4, 12×3/6, 14×3/6, 16×4/8, 20×4/8, 24×5/10; TBI ball screws SFU1204, 1605, 1610, 2005, 2505, 2510 and SFB1620, 2010, 2020 |
| Screw ends | Bearings inside the end plates (default), or TBI FK/FF flanged support units with shaft ends machined to the catalog. T8 and Tr10 are too thin and can only use the former, see below |
| Square screw | Sq10×2, 12×2, 14×2, 16×2, 20×2, 22×5, 24×5, 24×8 (sizes per IS 4694); the bronze flange nuts are not stock items and are marked as made to order |
| Rack and pinion | KHK racks with mounting holes, module 1, 1.5, 2, 2.5 and 3; straight, helical or herringbone teeth, see below |
| Belt | GT2 2M (6/9), GT3 3M (9/15), GT3 5M (15/25), S3M (10/15), S5M (10/15/25), HTD 3M (9/15), HTD 5M (15/25); the belt can run vertically or horizontally |
| Stepper motors | MotionKing 17H2A/23H2A/34H2A, StepperOnline 17HS, Leadshine CS-M closed loop |
| Servo motors | Delta ECMA-C 50 W–1 kW, Yaskawa Σ-7 SGM7J 50 W–750 W; optional brake |
| Motor position | Left or right; above or below for a horizontal belt |
| Connection | Direct, belt offset, or gear offset (beside or below), with adjustable reduction ratio, tooth counts and module |
| Coupling | Rigid clamp, slit flexible, jaw or disc; outside diameter and length automatic or custom. Belt drives can be connected "through a coupling" (經聯軸器), which gives the pulley its own bearings |
| Limit switches | Roller microswitch or M8 proximity; the left and right ones are enabled separately and each can be in front or behind |
| End stops | None (default), polyurethane (PU 90A) or nylon (PA6); round (cylinder, compressed along its axis) or square, see below |

The front is −Y and the right side is +X. Dimensions set to "automatic" (自動) are calculated from the other parts. If a combination does not fit, the program explains why and does not generate a wrong model.

### Locating the rails and blocks

For [SBR guides](docs/範例/上下承靠_SBR.json) and [linear rails](docs/範例/上下承靠_線性滑軌.json), set the base and carriage independently. Both options are off by default. Each defaults to an **inward-facing shoulder with a 2 mm projection**. Choose an integral shoulder (凸邊) or dowel pins (PIN), then the inner (靠內) or outer (靠外) side. On a single rail, the inner side faces the screw.

| Setting | Location | Dowel option |
|---|---|---|
| [Base plate · 導軌承靠邊](docs/window_rail_shoulder.png) under ② 底座 | One side of each rail or SBR support foot. Measure up from the rail seat. | 2 pins per rail |
| [Carriage · 滑塊承靠邊](docs/window_block_shoulder.png) under ③ 導軌 | Under 滑塊承靠排, choose the left (左側) or right (右側) row. Only the selected row has a locating feature. Measure down from the top of the block. | 2 pins per block in the selected row |

In the single-axis preview, select **Right (右)** to look from +X toward −X. The left row is at −Y and the right row at +Y, regardless of motor position. On the left row, the inner face is the right face of each block. On the right row, it is the left face. With a single rail the program selects the only row automatically. You can still choose which face contacts the shoulder or pins.

![Right view showing outer contact on the left row of SBR blocks and inner contact on the right row of linear guide blocks](docs/rail_shoulder.svg)

New JSON files use `left` or `right` for `carriage.datum_rail`. Existing files using `front` (left) or `back` (right) still open. The contact face uses `carriage.shoulder_side` with `inward` or `outward`.

Set the shoulder width, pin diameter and insertion depth independently for the base plate and carriage. The defaults are **3 mm wide shoulders**, **Ø4 mm pins** and **6 mm insertion depth**.

- [Pin positions and hole clearance](docs/範例/承靠細節_PIN位置與孔底間隙.json). Measure to the pin center from each end of the base plate for rail pins, or from each end of **each block** in the selected row for carriage pins. Set `pin_tail` and `pin_motor` independently. Zero lets the program find a clear position at that end. Hole depth equals insertion depth plus `pin_clearance` (default 0.5 mm), giving a default hole depth of 6.5 mm.
- A pin can be placed past the midpoint. Keep the tail pin closer to the tail than the motor pin, with enough material between bores. In this example the base bores are 7.3 mm deep and the carriage bores are 6.75 mm deep.
- [Shoulder length and relief](docs/範例/承靠細節_凸邊長度與避讓.json). Set `mode` separately in `base.rib` and `carriage.rib`. The default `auto` spans the whole base plate or follows the selected blocks on the carriage. Use `length` to set the length and center `offset` (positive toward the motor), or `ends` for individual `tail` and `motor` setbacks from the plate ends.
- A zero setback puts the shoulder flush with the plate end. Automatic rail spacing allows for the bearing retainer and screw heads near an inward shoulder. Automatic carriage width keeps outward shoulders clear of rounded corners.
- On linear rails, the program lowers the base shoulder when necessary to clear the blocks. It keeps a full-height strip against the rail (`base.shoulder_land`, default 0.3 mm wide) and leaves at least `base.shoulder_clearance` under the blocks (default 0.2 mm).

The total projection below the carriage equals the spacer thickness plus the effective projection. Plate stock includes integral shoulders. With automatic carriage thickness, the plate can also grow to accommodate deeper pin holes. With MGN9H, set the base pin projection to 1.8 mm or less to clear the block.

### Mounting a telescopic cover or bellows

Each [cover](docs/window_cover_mounts.png) has **eight fastening points**. Two tabs at each end carry two through holes apiece. The fixed end bolts to the end plate or extension brackets. The moving end bolts to the carriage plate. The [mounting example](docs/範例/護罩鎖付_端板與延伸支架.json) uses an end plate for the peaked cover at the tail and brackets for the bellows at the motor.

The generator tries M4 low-head screws with Ø4.5 mm clearance holes first, then M3 with Ø3.4 mm holes where space is tight. Check the hole spacing, thread sizes and screw lengths in the parts list or calculation report against the supplier’s end frame before machining.

### Screw support units

![Support units](docs/support_units.png)

With "FK/FF support units" (FK／FF 支撐座), the motor end uses the fixed-side FK and the other end the supported-side FF. Both bolt to the outside of the end plates, and the screw is inserted from the flange side. The parts list gives the shaft end dimensions of the complete screw (journals, end threads, motor-side shaft diameter, retaining ring grooves).

| Screw | Fixed side | Supported side |
|---|---|---|
| Tr12 | FK8 | FF10 |
| SFU1204, Tr14, Tr16 | FK10 | FF10 |
| SFU1605/1610, SFB1620 | FK12 | FF12 |
| SFU2005, SFB2010/2020, Tr20, Tr24 | FK15 | FF15 |
| SFU2505/2510 | FK20 | FF20 |

The threads of Tr16 and Tr24 are deeper, and the size recommended by the catalog would cut into the thread root, so the next smaller support unit is used. The plate of an offset motor is raised on standoffs to clear the flange and lock nut. BK/BF pillow-block units are not implemented because the end plates of this mechanism already accept the flanged type directly.

### Rack and pinion

![Tooth types: straight, helical, herringbone](docs/rack_teeth.png)

Choose rack and pinion (齒輪齒條) under "④ 傳動", then the tooth type (齒型), the rack and the number of pinion teeth ([screenshot](docs/window_rack.png)). The rack is screwed to the side of the base; the motor and pinion travel with the carriage.

| Teeth | In stock | Made to order | Axial force |
|---|---|---|---|
| Straight (直齒) | KHK SRFK1 and SRFD1.5/2/2.5/3 with SS pinions | — | None |
| Helical (斜齒) | Module 2 and 3 with a 15° helix: KHK SRHFD2/3 (right hand) with SH pinions (left hand) | Other modules or angles (8–30°) | Along the motor shaft: tangential force × tan β |
| Herringbone (人字齒) | No stock racks with mounting holes found | All | Both halves cancel out |

- The number of pinion teeth is automatic or any listed in the catalog, with plain or hardened tooth surfaces. If one rack is too short, several are joined and cut to whole teeth.
- Made-to-order teeth keep the width, height and holes of the straight rack of the same module. **Their allowed forces are estimates**; have the gear maker check them before ordering.
- The pinion sits directly on the motor shaft, so there is no reduction and no self-locking. Backlash is about 0.1–0.4 mm and is listed in the design calculation. Vertical axes need a motor with a brake.
- Only two rails and a directly coupled motor are supported. Limit switches must be on the side opposite the motor. Two X axes with racks can only be coupled by two synchronized motors.
- The results list the radial and axial loads on the motor shaft; compare them with the limits in the motor catalog.

### End stops

![End stops](docs/stops.png)

They work with both screw and belt drives and with every guide type, and each axis of a two-axis stage has its own settings. There are two at each end, placed symmetrically left and right on the inside of the end plate, where the end face of the carriage plate hits them.

- Diameter (or side length) 12–60 mm and length 8–50 mm. The length cannot exceed the diameter or side length, because slender stops buckle under compression. In automatic mode the length is 15 mm and the diameter is 20, 18 or 15 mm depending on the space
- The screw head is recessed deeper than the allowable compression, so the carriage cannot touch the screw even when the stop is compressed
- The base is lengthened automatically to keep this order: limit switch → another 2 mm of travel before touching the stop → the carriage still clears the end plate when the stop is compressed to its limit
- If needed, the end plate is raised to near the top of the carriage plate so that the stops can meet the carriage. When only part of the carriage plate's height presses on a stop, the report uses the actual contact area
- The report lists the equivalent mass (including motor and screw inertia), compression and peak impact force for an impact at working speed, and warns when the allowable compression is exceeded (25 % for polyurethane, 1 % for nylon). Nylon is hard and absorbs almost no impact, which makes it suitable for low-speed positioning stops

### Aluminum extrusions

| Series | Sizes with catalog weight and moment of inertia |
|---|---|
| European 20, slot 6 | 20×20, 20×40, 20×60, 20×80 |
| European 30, slot 8 | 30×30, 30×60 |
| European 40, slot 8 | 40×40, 40×80 |
| European 40, slot 10 light | 40×40, 40×80, 80×80 |
| European 45, slot 8 | 45×45, 45×90 |
| European 45, slot 10 light and heavy | 45×45, 45×90, 90×90 |
| Japanese 20 (4 series, M4 nuts) | 20×20, 20×40 |
| Japanese 30 (6 series, M6 nuts) | 30×30, 30×60, 30×90, 60×60 |
| Japanese 40 (8 series, M8 nuts) | 40×40, 40×80, 40×120, 40×160, 80×80, 80×120, 80×160 |
| Japanese 45 (8 series) | 45×45, 45×90 |
| Japanese 50 (8 series) | 50×50, 50×100, 100×100 |

Weight and deflection use catalog values. Other sizes can also be generated, but the screen notes that they were not found in the catalogs checked, and weight and moment of inertia are calculated from the shape instead. Make sure you can buy them before ordering. T-slot nuts for European and Japanese profiles are not interchangeable. The slot of the Japanese 20 profile does not accept M5, so it cannot be used with HGH20CA or HGH25CA.

### Plate materials

| Material | Density g/cm³ | Elastic modulus N/mm² | Yield strength N/mm² |
|---|---|---|---|
| A5052-H112 | 2.68 | 70000 | 125 |
| A6061-T6 | 2.70 | 69000 | 275 |
| A2017-T4 | 2.79 | 69000 | 196 |
| A7075-T6 | 2.80 | 72000 | 471 |
| SS400 | 7.85 | 205000 | 216 |
| S45C (normalized) | 7.84 | 205000 | 343 |
| SUS304 | 8.03 | 197000 | 206 |

The material affects weight, motor load, deflection of the Y axis base plate, the BOM and the report. **Yield strength is used for the estimates of the failure ranking below; it is not proof of strength.**

## Output

"Export all…" (輸出全部…) writes the following (file names use `xy_table` for a two-axis stage and `xyz_machine` for a three-axis stage):

- `linear_axis.step`: the complete assembly, with every part named
- `linear_axis.stl`
- `加工件\`: a STEP file for each machined part, plus a DXF for plates. Layers: `OUTLINE` for the outline, `THRU` for through features, `BLIND_深度` and `CBORE_深度` with the depth (深度) in the name, and `_BACK` appended for holes on the back. DXF notes give entry coordinates and drilling directions for side holes. See the STEP file for the full geometry.
- `零件表.xlsx` (BOM: specification, material, quantity, unit weight, total weight, drawing file name and notes, with formulas for the totals) and the same content in `零件表.csv`
- `設計計算書.docx`: summary of checks, design conditions, the formula and substituted values for every step, warnings, assumptions and data sources; the last chapter lists the meaning and unit of every symbol; the designer, checker and date fields are left blank
- Two images, front and rear, and `linear_axis.json` (which can be reopened)

## Command line and AI agents

```
cnc-gen example extrusion_rail_belt > axis.json
cnc-gen calculate axis.json
cnc-gen export axis.json -o output
cnc-gen render axis.json -o axis.png --view iso-back
cnc-gen table-example h_legs_on_side > table.json
cnc-gen xyz-example xz_portal > machine.json
claude mcp add cnc-gen -- C:\path\to\cnc-gen.exe mcp
```

## Scope of the calculations

- Thrust, inertia, and acceleration, constant-speed, deceleration and RMS torque, compared with the motor's peak and continuous torque
- Screws: critical speed, buckling, d·n ≤ 50000 and life; for trapezoidal and square screws, thread surface pressure and self-locking (of the trapezoidal ones, only the single-start T8×2, Tr10×2, 12×3, 14×3, 16×4, 20×4 and 24×5 count as self-locking). Heating of the nut in continuous high-speed operation is not calculated
- Thrust in N: what the motor can push at the working speed (already divided by the safety factor 1.5), what the drive allows and its weakest part, and what is left for machining after friction and gravity
- Stretch, torsional lag and stiffness (N/µm) of the screw; deflection, bending stress and natural frequency of a single-axis base held only at both ends; natural frequency of the beam or frame of two- and three-axis machines, estimated from its deflection. Belt stretch and the deformation of nuts, bearings, blocks and joints are not calculated
- FK support units: static axial load and speed limit
- Rack and pinion: allowed forces for tooth bending and tooth surface of the rack and pinion, radial and axial loads on the motor shaft, and the extra block load because the rack pushes at the side. Dynamic loads at high speed, wear and lubrication are not calculated
- Belts: tension and minimum tooth count. The belt of an offset motor is checked separately
- End stops: the motor is assumed to be off, with all impact energy absorbed by the stops and shared equally by both. Thrust from a motor that keeps driving, heating from repeated impacts and the strength of the end plate screws are not calculated. When only part of the area is compressed the shape factor is approximate, so actual compression will differ
- Block life, round shaft deflection, coupling torque, drop protection for vertical axes on power loss, and part interference

The single-axis page defaults to a centered load. Use `load.engineering.center_mm` for an offset center of mass and `point_xy_mm` for the cutting force location. With several blocks per rail, the carriage is assumed to be rigid: load is shared equally, and moments are distributed by distance from the center. A very long carriage will flex, so the blocks nearest the load actually carry more. These are estimates for selecting components, not proof of strength.

For a two-axis stage, the program also calculates the thrust and torque of the X axis carrying the Y axis and load, block life under offset center of gravity and acceleration moments, and deflection of the Y axis base. When coupled, the motor drives both X axes, and the program also checks the long belt's tension, or the long shaft's critical speed, torsion and coupling torque. Stretch of the long belt is not calculated. Connecting plates, upright plates, feet and screws are only estimated in the failure ranking. The cutting force of each axis is included in the thrust only; its moments are considered in the failure ranking.

For a three-axis stage, the program further calculates block life for the Z axis; thrust, torque and block life of the axis carrying Z (with Z at both its highest and lowest positions); and deflection of the beam or cantilever (plus column tilt for a single column; with X separate, the deformation of the triangular bracket including braces, plus the tilt caused by bending of the Y base). Mounting plates, corner plates, foot plates and screws are only estimated in the failure ranking; torsion of the axes and deformation of the joints are not calculated. The cutting force of each axis is included only in the thrust, so calculate rigidity separately for a machine intended for milling. The workpiece and tool are not part of the model and are not checked for interference.

### Recommended load (建議負載)

The top right of the window, section 1 of the calculation report and `recommended_load` in the JSON list the recommended load (建議) and the load limit (上限) in kg for each place, and the check that reaches its limit first:

- Single axis: one value each for lying flat with the whole base bolted to an even surface, lying flat but held only at both ends (base deflection up to 0.1 mm), and upright (used as a Z axis)
- Two axes: the table top (Y carriage), and how much more the X carriage could take
- Three axes: the Z axis (tool, spindle or gripper), the table with the workpiece, and how much more the other carriages could take

The parts stay as they are and only that mass is changed, to find the largest value with which every load-dependent check passes, rounded down: this is the limit. The recommended value also keeps the load inertia ratio of stepper motors within 10; if it is higher even without a load, only the limit is given. Speed, acceleration, extra force and the other loads stay as set, so the values change with them, and the places cannot all be loaded to the maximum at once. Moments from an off-center load on the single-axis page, and everything listed above as not calculated, are not included.

### Failure ranking (失效排行)

Enter the cutting forces along X, Y and Z, and the program lists what fails first and how, and colors the weakest part red in the 3D preview (click another entry to mark that one; red shows through the parts in front). It appears on the right of the window, in section 1 of the calculation report and as `failure_ranking` in the JSON. The parameters are in `cutting`:

| Parameter | Meaning | Default |
| --- | --- | --- |
| `x`, `y`, `z` | Cutting force (N); both directions are tried, all three act together | 0 |
| `height` | Height of the cut above the face of the carriage with the workpiece (mm) | 30 |
| `tool` | Three axes only: tool tip below the lower edge of the Z carriage (mm); its distance from the face of the Z carriage is `load_height` | 40 |

Without a cutting force only weight and acceleration count. The safety factor tells how many times the load may grow before failure (for speeds, the speed). Entries are sorted by safety factor ÷ wanted value:

- Blocks: static load and moments in three directions (wanted: 3; THK suggests 2–5 with vibration), and life when always cutting with this force
- Screws: tension, shear and moments shared by position, compared with the preload of class 8.8 screws at a joint friction of 0.1 (wanted: 1.5). For rails only the two screws nearest to a block count
- Plates, profiles and braces: cut by many planes; the combined stress from area and second moments is compared with the yield strength (wanted: 2)
- Motor, screw, belt, coupling and deflection: the existing checks, repeated with the cutting force added to the thrust

The middle and both ends of every travel, all directions of the force, and acceleration are tried, and the worst counts.

**These are estimates by hand formulas, not finite element analysis: good for finding weak points, not proof of strength.** Moving parts are taken as rigid. Stress concentration at holes, local deformation of thin walls, resonance, fatigue, and crushing or stripping at screws are not calculated. For small parts such as end plates, motor plates, nut brackets, switch brackets and stops, only the screws are checked, not the plate itself. The slot load of S20 profiles (500 N) and the static load of LM8 bearings (380 N) are estimates without a catalog value; the drawn profile sections are within 20% of the catalog moments of area.

## Sources of dimensions

Checked against catalogs:

- Ball screws: [TBI Motion catalog](https://anaheimautomation.com/media/anaheim/files/manuals/forms/L011848_-_Catalog.pdf) (chapters 2-4, equations 1-4), [SFU dimension table](https://anaheimautomation.com/media/anaheim/literature/manuals/linearcomponents/L010974%20-%20SFU%20Ball%20Screw%20Spec%20Sheet.pdf)
- Screw support units and shaft end dimensions: TBI Motion [FK](https://anaheimautomation.com/media/anaheim/files/manuals/linearcomponents/L011176_-_TBI_Support_Unit_FK_Series.pdf) (loads and speeds on the [product page](https://anaheimautomation.com/linear-components/linear-component-accessories/ball-screw-support-units/tbi-bsc-su-fk/)), [FF](https://anaheimautomation.com/linear-components/linear-component-accessories/ball-screw-support-units/tbi-bsc-su-ff/)
- T8 nut: [Handson MCH1178](https://handsontec.com/dataspecs/linear%20motion/T8-Copper-Nut.pdf), including the 1.5 mm raised lip on the outside of the flange
- Tr bronze flange nuts: [Automotion L1331](https://www.automotioncomponents.co.uk/media/files/datasheet/l1331-flanged-bronze-nuts.pdf), identical to [TransDev FFR](https://www.transdev.co.uk/hardware/trapezoidal-lead-screws-nuts/trapezoidal-nut-specifications/trapezoidal-nut-type-ffr/) (for Tr20/24, the flange holes are 6.5 at TransDev and 7 at Automotion); root diameter: [DIN 103 thread table](https://amesweb.info/Screws/trapezoidal-thread-chart.aspx)
- Racks SRFK and SRFD (straight) and SRHFD (helical): [KHK rack catalog 2025](https://khkgears.us/media/yzroimcg/catalog-2025-racks.pdf); helical SH pinions: [KHK helical gear catalog 2025](https://khkgears.us/media/3brezdia/catalog-2025-helical-gears.pdf); straight SS pinions: KHK spur gear catalog 2025
- GT2 2M belts: [Handson HT-GT2-06](https://www.handsontec.com/dataspecs/gt2-belt-B.pdf); tension, pitch line and minimum tooth count: [SDP/SI handbook](https://sdp-si.com/D820/PDFS/Technical-Section.pdf), tables 3, 4 and 8
- GT3 and HTD belt sections and standard lengths: [Gates catalog](https://docs.rs-online.com/426e/A700000007255720.pdf); allowable tension by width: [Gates design manual](https://docs.rs-online.com/5016/0900766b8002d3b7.pdf), pages 90–91 (fiberglass cord)
- S3M and S5M belt sections: [ZZR S3M](https://www.zzr-parts.com/timing-belt/open/s3m-pu-open/), [S5M](https://www.zzr-parts.com/timing-belt/open/s5m-pu-open/)
- Linear rails MGN and HGH: [HIWIN MG 2025](https://s3.amazonaws.com/www.motionusa.com/hiwin/2025/MG%20Series-2025.pdf), [HG series](https://www.slideshare.net/slideshow/dre-linear-guide/50125925)
- SCS and SBR bearing blocks: [SCS](https://www.phidgets.com/productfiles/LMN4200/LMN4200_0/Documentation/LMN4200_0_DataSheet.pdf), [SBR](https://www.phidgets.com/productfiles/LMN4204/LMN4204_0/Documentation/LMN4204_0_DataSheet.pdf)
- SBR16/20/25/30 aluminum supports (height, base width, hole spacing, hole diameter, pitch, neck): [SAIVS](https://saivsautomatic.com/linear-guides/sbr-series-linear-guide-158.html), [LTC Bearing](https://www.ltcbearing.com/slide-unit-sbr-service), [Vallder](https://vallder.com/product/sbr-a/); the dimensions listed by all of them agree
- Outside diameter and length of LM-UU linear bearings: [THK LM catalog](https://cdn.shopify.com/s/files/1/0541/6638/8905/files/A700000007487608.pdf), page A4-44
- Jaw couplings: [KTR ROTEX GS 9–24](https://www.almotion.nl/wp-content/uploads/2022/07/Rotex_Almotion.pdf)
- Weight and moment of inertia of aluminum extrusions: [haluminium 20 series](https://fabacademy.org/2021/labs/agrilab/students/antonio-anaya/files/week10/profile_alum_2020_datasheet.pdf), [Ganter GN 10b](https://assets.berger-tools.co.uk/pdfs/Aluminium_Profile_Information.pdf) (30 slot 8, 40/45 slot 10), RS PRO [1](https://docs.rs-online.com/915c/A700000016255136.pdf), [2](https://docs.rs-online.com/049f/A700000015511948.pdf) (45 slot 8), [Nan Ying NM](https://irp.cdn-website.com/d71cabb9/files/uploaded/%E9%8B%81%E6%93%A0%E5%9E%8B%E6%8A%80%E8%A1%93%E8%B3%87%E6%96%99.pdf) (Japanese); slot opening and lip of the Japanese profiles: [HellermannTyton comparison table](https://www.hellermanntyton.co.jp/library/dr/leaflet/aflm.pdf)
- Failure ranking: static loads and moments of the blocks from the HIWIN documents above; static loads of LM-UU: [CWL](https://www.cwlbearing.com/linear-motion-bearings/); safety factors: [THK](https://www.thk.com/eu/en/products/lm_guide/selection/0005/); preload of class 8.8 screws: [TR Fastenings](https://www.trfastenings.com/knowledge-base/metric-screws/Pre-load-and-Tightening-Torques-Coarse-Metric-Threads) (M2 and M10 are estimates); slot loads of slots 8 and 10 and the yield strength of 6063 (195 N/mm²): Ganter GN 10b above; other profiles use 145 N/mm² for A6063-T5 (Nan Ying)
- Material properties: [Miki Pulley table of metal properties](https://www.mikipulley.co.jp/en/resources/selection-calculation-guide-physical-mechanical-properties-metals); the yield strength of A6061-T6 comes from the Nan Ying document above
- Compression curve, shape factor and allowable compression of 90A polyurethane: [Boedeker polyurethane technical guide](https://www.boedeker.com/Portals/0/Documents/Boedeker%20Plastics%20Polyurethane%20-%20Technical%20Guide.pdf), figure 3 (read from the chart, about 5–10 % error). [Gallagher](https://gallaghercorp.com/?p=135) is stricter for frequent dynamic compression: only 15 % at more than one cycle every 3 seconds
- Motors: MotionKing MK1301 and 34H2A data sheets, StepperOnline drawing A0842, Leadshine CS catalog, Delta ASDA-A2R catalog, Yaskawa Σ-7 rotary motor manual. Speed–torque curves were read from charts, with about 5 % error

**Check against the actual parts before ordering or machining:**

- The pitch line and allowable tension of S3M/S5M come from search excerpts of the MISUMI catalog (the site does not allow programs to read the original page) and have been multiplied by 1/2 and 2/3 as it instructs
- Outside diameter, pitch and root diameter of square screws come from the [IS 4694 table by Dajin Precision](https://www.dajinprecision.com/news/140--square-thread-dimensions-chart-mm--inches-profile-angle-calculation--standard) and were not compared with the standard itself; the nuts have the outer shape of trapezoidal nuts of similar size
- Helical sizes that are not in stock and all herringbone teeth: shapes and allowed forces are derived from the straight catalog parts and are not catalog values
- The catalog rates the tooth surface of pinions against gears of the same kind; the program converts this to a rack
- Ball screw root diameters are estimates
- FK/FF support units: the lock nut outside diameters are estimates; the bearings inside the FF units are inferred from bore and width as 608, 6000, 6002 and 6204; retaining rings follow DIN 471. The bearings inside the FK units are not drawn and their life is not calculated
- With "bearings inside the end plates", the journals, bearings and lock nuts at the screw ends are an arrangement chosen by the program, not a catalog set. Tr10 has no turned journals: the screw passes directly through the 6000ZZ bearings and is held by shaft collars
- Lateral hole spacing of the SBR25 support: the program uses the 35 mm given by three manufacturers, but the [VEVOR manual](https://d2v0huudrf11kh.cloudfront.net/vevor-center-goods/Linear_Guide_Rail_1683713889306_1683769089674.pdf) says 40 mm. Confirm before buying
- The allowable tension of spliced belts is estimated at one half; follow the manufacturer's data
- The weight and moment of inertia of European 40 slot 8 come only from a search excerpt of the RS PRO data sheet; the original was not read. The directions of the two moments of inertia for 40×80 were assigned by magnitude
- The internal shape of the extrusion sections is approximate (used for appearance and interference). The center hole size in the end faces of Japanese profiles and the length of all T-slot nuts have not been verified
- No reliable weight and moment of inertia were found for the Japanese MISUMI/SUS profiles (30 slot 8, 40 slot 10), so they are not included
- The density and elastic modulus of SS400 and the elastic modulus of A5052 are typical values
- Rigid, slit and disc couplings, microswitch hole spacing and NEMA 24 flange thickness use common dimensions
- The diameter, length and counterbores of the end stops are chosen by the program to fit the space and do not correspond to a manufacturer's metric stock item. If you buy finished stops, enter their actual dimensions
- The compressive modulus of nylon (2760 N/mm²) and its density come from a search excerpt of the [MC 907 data sheet](https://www.polymershapes.com/wp-content/uploads/2020/04/Polymershapes_MitsubishiChemicalAdvancedMaterials_DataSheet-Nylatron-MC-907.pdf); the 1 % allowable compression is a value adopted by the program
- Pulley tooth profiles are simplified and cannot be used directly for machining

## Checks

`cargo test` generates hundreds of combinations of single-, two- and three-axis stages and verifies that every part is a closed solid and that no parts interfere with the carriage at the center and at both ends. The window runs the same interference check on the current design.

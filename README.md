# CNC 產生器

[繁體中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

選好底座、導軌、傳動、馬達位置，程式就產生整組機構：3D 模型、BOM 零件表、加工圖與設計計算書。上方可切換三個頁面：**單軸致動器**、**雙軸平台**與**三軸平台**。

![單軸](docs/window.png)

![雙軸](docs/window_h.png)

![長軸連動](docs/window_link.png)

![三軸](docs/window_xyz.png)

## 開啟

直接執行 `target\release\cnc-gen-gui.exe`（單一檔案，不需安裝）。重新編譯：`cargo build --release`。

## 雙軸平台

| 項目 | 選項 |
|---|---|
| 十字型 | Y 軸橫跨在一支 X 軸的滑台上 |
| H 型 | 兩支 X 軸撐住 Y 軸（橫樑）兩端，X1 在前、X2 在後 |
| H 型的連動 | 兩顆馬達（**必須同步**）、長皮帶、長軸，見下方 |
| 橫著／立著 | X1、X2、Y 各自選（有連動時 X1、X2 相同）。立著是整支軸繞行程方向轉 90°，滑台朝側面，行程仍是水平 |
| 馬達在左／在右 | 每一軸各自選；Y 軸是前端／後端 |
| 馬達橫躺／直立 | 每一軸各自選。只有皮帶傳動可以直立，螺桿的馬達一定沿著螺桿方向 |
| 墊高 | X1、X2 一支橫著、一支立著時，較矮的那支要墊高：**底板墊高**（底座下加墊高座）或**滑座墊高**（滑台上加墊高塊；超過 42 mm 改成底板加兩片側板） |
| 連接件材質 | 連接板、直立板、肋板、腳座、墊高件一起選 |
| 其他 | 兩腳間距、連接板厚度（都可自動）、負載重心離滑台面的距離 |

X 軸在下，往右 (+X)；Y 軸在上，往後 (+Y)。X 和 Y 的行程、底座、導軌、傳動、馬達、極限開關分開設定，選項和單軸頁相同；X1、X2 只有姿勢和馬達位置可以不同。程式會自動加上連接板、直立板、肋板、墊高塊，以及立著的 X 軸要用的腳座（底板有 Ø9 孔鎖到機台）。橫著的 X 軸用它自己底座的安裝孔或溝槽固定。

Y 軸馬達放在底座下方或背面時，連接處會自動讓開：H 型縮短兩腳間距，十字型則讓 Y 軸偏移一點。

選「底板墊高」時，若 X 軸的皮帶馬達高過滑台、擋到 Y 軸，滑台上仍會另外加墊高件讓開。

![一支橫著、一支立著，滑座墊高](docs/h_mixed.png)

### H 型的連動

| 方式 | 做法 | X 軸傳動 |
|---|---|---|
| 兩顆馬達 | 兩支 X 軸各一顆，由控制器同步 | 螺桿、皮帶 |
| 長皮帶 | 一顆馬達。兩支 X 軸各裝一個連動帶輪，中間繞一條環形長皮帶，並附可調的張緊輪 | 螺桿（帶輪在馬達對面的尾端）、皮帶（帶輪在馬達旁，馬達要直結） |
| 長軸 | 一顆馬達。長軸用兩個聯軸器接起兩邊帶輪的軸，聯軸器型式和 X 馬達的相同 | 只能用皮帶。螺桿和長軸垂直，要加傘齒輪，沒有做 |

- 選了連動，而且 X 軸是皮帶傳動時，皮帶方向由程式決定，帶輪一律有自己的軸與軸承。
- 長皮帶的齒數必須是整數，所以兩腳間距會調整零點幾 mm。自動時優先選現成的閉口皮帶；沒有合適長度時標示「訂製接合環形」，容許拉力以一半計。
- 長軸直徑自動時，選臨界轉速夠高、扭轉落後不超過 0.1 mm 的最小直徑（8–30 mm，受聯軸器孔徑限制）。
- 皮帶傳動的 X 軸立著又要連動時，兩支朝同一側，不是鏡像；否則兩個滑台會往相反方向走。

H 型的兩支 X 軸設定相同、都立著，且沒有用皮帶連動時，互為鏡像。零件名稱「X1」是前面那支、「X2」是後面那支，只寫「X」的兩支共用。

## 三軸平台

![四種組合方式](docs/xyz_types.png)

| 組合方式 | 誰動 | 機架 |
|---|---|---|
| Z 搭在 Y 上 | X 帶著 Y、Y 帶著 Z，工件不動；下面可以是十字型或 H 型 | 不需要 |
| Z 獨立於 XY | XY 平台移動工件，Z 固定在上方 | 立柱加橫樑 |
| X 獨立、YZ 一起 | X 在前面單獨移動工件；Y 在 X 後面前後移動，用三角架帶著 Z | 全部在 X 後面，不跨過 X：Y 底座下面用立柱墊高，或不墊高 |
| Y 獨立、XZ 一起（龍門型） | Y 單獨移動工件，X 固定在加高的立柱上並帶著 Z | 立柱，X 軸底座本身當橫樑 |

- **機架**：龍門（兩支立柱）或單柱懸臂（可選哪一側）；X 獨立時可選前後兩柱、單柱，或**不墊高**。歐規／日規鋁擠型，格數可選。附腳板（M8 沉頭孔鎖機台）、角板或安裝板。
- **立柱加高**：立柱比最低需要的高度再高多少。自動時，Z 軸固定部分下面留 50 mm 給工件，加高多少就多多少。
- **Z 下方淨空**：Z 滑台在最低點時下緣有多高，填了就由它決定立柱高度。Z 搭在 Y 上時從機台面算起，其他從下面那支軸的滑台面算起。太小時會告訴你最少要多少。
- **Z 滑台面方向**：裝 Z 的軸橫著時可選朝左／朝右（XZ 一起時是朝前／朝後）；X 獨立時固定朝前；立著時和那支軸的滑台同方向。
- **Z 三角架**（X 獨立時）：Z 背後一支直樑，Y 滑台上一支橫樑，兩側各一支斜撐從直樑頂端拉到橫樑尾端，轉角兩側另有角板。直樑會往上延伸到讓斜撐夠陡（最多比 Z 底座高 120 mm）。斜撐可以取消；放不下時會在注意事項說明。
- **Y 不墊高**（X 獨立時）：Y 底座直接鎖在機台面，橫樑低低地跟著 Y 滑台走。底座下面不能有馬達。Y 走到最前面時三角架會伸到 X 滑台上方，離滑台面不高，注意事項會寫出工件後緣可以到哪裡；工件又高又寬時請改用立柱。
- **X 獨立**：Y 只能橫著。三角架用機架同系列的鋁擠型，墊高時 Y 行程越長、橫樑就越長。Y 底座用板材時會被三角架壓彎，視窗選這種方式時會自動把板材換成歐規 40 鋁擠型，可以再改回來。
- 後三種方式，Z 負載的重心會對準工件滑台的中央。裝 Z 的軸太短、立柱放不下時，它的底座會自動加長，注意事項會寫加長多少。
- Z 軸的行程、螺桿、馬達、導軌、極限開關在「單軸設定」選「Z 軸」修改，選項和單軸頁相同。Z 會因重力下滑，要用自鎖螺桿或附煞車的馬達，檢核會提醒。

![X 獨立：YZ 在後方](docs/xyz_behind.png)

## 單軸可以選什麼

| 項目 | 選項 |
|---|---|
| 底座 | 板材（厚度、寬度）、鋁擠型（歐規 7 種、日規 5 種，1–2 支），見下方 |
| 材質 | 底板、滑台、其他板件各自選，見下方 |
| 導軌 | 線性滑軌 MGN9H／12H／15H、HGH15／20／25CA；光軸 Ø6／8／10／12／13／16／20／25／30（兩端固定），Ø16／20／25／30 可全長支撐（只能裝在板材上） |
| 滑塊數量 | 每軌 1–8 個（兩軌共 2–16 個），等距排列；滑台與底座會跟著變長 |
| 螺桿 | T8 梯形（導程 2／4／8）；Tr 梯形配青銅法蘭螺帽 Tr10×2／4、12×3／6、14×3／6、16×4／8、20×4／8、24×5／10；TBI 滾珠螺桿 SFU1204、1605、1610、2005、2505、2510，SFB1620、2010、2020 |
| 螺桿兩端 | 端板內裝軸承（預設），或 TBI FK／FF 法蘭支撐座加上照型錄加工的軸端；T8、Tr10 太細，只能用前者，見下方 |
| 皮帶 | GT2 2M（6／9）、GT3 3M（9／15）、GT3 5M（15／25）、S3M（10／15）、S5M（10／15／25）、HTD 3M（9／15）、HTD 5M（15／25）；皮帶可垂直或水平放 |
| 步進馬達 | MotionKing 17H2A／23H2A／34H2A、StepperOnline 17HS、Leadshine CS-M 閉迴路 |
| 伺服馬達 | 台達 ECMA-C 50 W–1 kW、安川 Σ-7 SGM7J 50 W–750 W；可選附煞車 |
| 馬達位置 | 左側或右側；水平皮帶可選上方或下方 |
| 連接 | 直結、皮帶偏置、齒輪偏置（旁邊或下方），可設定減速比、齒數、模數 |
| 聯軸器 | 剛性夾持、切槽撓性、梅花、膜片；外徑與長度可自動或自訂。皮帶傳動可選「經聯軸器」，讓帶輪有自己的軸承 |
| 極限開關 | 滾輪微動或 M8 近接；左、右各自可開關、各自選前面或後面 |
| 行程兩端擋塊 | 不裝（預設）、優力膠（PU 90A）、尼龍（PA6）；圓形（圓柱，沿軸向受壓）或方形，見下方 |

前面是 −Y，右側是 +X。設成「自動」的尺寸會依其他零件算出來。放不下的組合會說明原因，不會產生錯的模型。

### 螺桿支撐座

![支撐座](docs/support_units.png)

選「FK／FF 支撐座」時，馬達端用固定側 FK，另一端用支撐側 FF，都鎖在端板外面；螺桿從凸緣那側穿入。零件表會列出整支螺桿的軸端尺寸（軸頸、端部螺紋、馬達側軸徑、扣環槽）。

| 螺桿 | 固定側 | 支撐側 |
|---|---|---|
| Tr12 | FK8 | FF10 |
| SFU1204、Tr14、Tr16 | FK10 | FF10 |
| SFU1605／1610、SFB1620 | FK12 | FF12 |
| SFU2005、SFB2010／2020、Tr20、Tr24 | FK15 | FF15 |
| SFU2505／2510 | FK20 | FF20 |

Tr16 和 Tr24 的牙比較深，照型錄建議的那一級會車到牙底，所以用小一級的支撐座。偏置馬達的板子會用間隔柱墊高，讓開法蘭和鎖緊螺帽。BK／BF 立座式沒有做，因為這個機構的端板已經可以直接鎖法蘭式。

### 行程兩端擋塊

![擋塊](docs/stops.png)

螺桿與皮帶傳動、每一種導軌都能裝，雙軸平台的每一軸分開設定。每端兩顆、左右對稱，鎖在端板內側，滑台板的端面撞上去。

- 直徑（邊長）12–60 mm、長度 8–50 mm，長度不可大於直徑或邊長（太細長受壓會挫曲）。自動時長 15 mm，直徑依空位取 20、18 或 15 mm
- 螺絲頭沉入擋塊，深度大於容許的壓縮量，壓縮後滑台也碰不到螺絲
- 底座會自動加長，讓順序固定為：極限開關 → 再走 2 mm 才碰到擋塊 → 擋塊壓到容許量時滑台仍碰不到端板
- 需要時端板會加高到接近滑台板頂面，擋塊才撞得到滑台。滑台板只有部分高度壓在擋塊上，計算書用的是實際接觸面積
- 計算書列出以工作速度撞上時的等效質量（含馬達與螺桿的轉動慣量）、壓縮量與最大衝擊力，超過容許壓縮量（優力膠 25 %、尼龍 1 %）會警告。尼龍很硬，幾乎不吸收撞擊，適合低速的定位擋塊

### 鋁擠型

| 規格 | 有型錄重量與慣性矩的尺寸 |
|---|---|
| 歐規 20 槽 6 | 20×20、20×40、20×60、20×80 |
| 歐規 30 槽 8 | 30×30、30×60 |
| 歐規 40 槽 8 | 40×40、40×80 |
| 歐規 40 槽 10 輕型 | 40×40、40×80、80×80 |
| 歐規 45 槽 8 | 45×45、45×90 |
| 歐規 45 槽 10 輕型、重型 | 45×45、45×90、90×90 |
| 日規 20（4 系列，M4 螺帽） | 20×20、20×40 |
| 日規 30（6 系列，M6 螺帽） | 30×30、30×60、30×90、60×60 |
| 日規 40（8 系列，M8 螺帽） | 40×40、40×80、40×120、40×160、80×80、80×120、80×160 |
| 日規 45（8 系列） | 45×45、45×90 |
| 日規 50（8 系列） | 50×50、50×100、100×100 |

重量與下垂用型錄值。其他格數也能產生，但畫面會標「查過的型錄沒有這個尺寸」，重量與慣性矩改依圖形計算，下單前要確認買得到。歐規和日規的滑塊螺帽不通用。日規 20 的槽口裝不進 M5，所以不能配 HGH20CA、HGH25CA。

### 板材材質

| 材質 | 密度 g/cm³ | 彈性係數 N/mm² | 降伏強度 N/mm² |
|---|---|---|---|
| A5052-H112 | 2.68 | 70000 | 125 |
| A6061-T6 | 2.70 | 69000 | 275 |
| A2017-T4 | 2.79 | 69000 | 196 |
| A7075-T6 | 2.80 | 72000 | 471 |
| SS400 | 7.85 | 205000 | 216 |
| S45C（正常化） | 7.84 | 205000 | 343 |
| SUS304 | 8.03 | 197000 | 206 |

材質會改變重量、馬達負載、Y 軸底板的下垂、BOM 與計算書。**降伏強度只供參考，程式沒有做強度檢核。**

## 輸出

「輸出全部…」會寫出（雙軸平台的檔名是 `xy_table`，三軸平台是 `xyz_machine`）：

- `linear_axis.step`：整組組合件，每個零件都有名稱
- `linear_axis.stl`
- `加工件\`：每個加工件的 STEP；板件另有 DXF。圖層 `OUTLINE` 外形、`THRU` 貫穿、`BLIND_深度`、`CBORE_深度`，背面的孔加 `_BACK`。側面的孔不在 DXF 裡，請看 STEP
- `零件表.xlsx`（BOM：規格、材料、數量、單重、總重、圖檔名稱、備註，合計用公式）與相同內容的 `零件表.csv`
- `設計計算書.docx`：檢核總表、設計條件、每一步的公式與代入數值、警告、假設與資料來源；設計／審核／日期欄留白
- 前後兩張圖片、`linear_axis.json`（可再開啟）

## 命令列與 AI 代理

```
cnc-gen example extrusion_rail_belt > axis.json
cnc-gen calculate axis.json
cnc-gen export axis.json -o 輸出
cnc-gen render axis.json -o axis.png --view iso-back
cnc-gen table-example h_legs_on_side > table.json
cnc-gen xyz-example xz_portal > machine.json
claude mcp add cnc-gen -- F:\Documents\Playground\cnc-generator\target\release\cnc-gen.exe mcp
```

## 計算的範圍

- 推力、慣量、加速／等速／減速與均方根扭矩，和馬達的瞬間、連續扭矩比較
- 螺桿：臨界轉速、挫曲、d·n ≤ 50000、壽命；梯形螺桿為牙面壓力與是否自鎖（只有單線的 T8×2、Tr10×2、12×3、14×3、16×4、20×4、24×5 算自鎖）；螺帽高速連續運轉的發熱沒有計算
- FK 支撐座：靜軸向負荷與轉速上限
- 皮帶：拉力、最少齒數。偏置馬達的皮帶另外檢查
- 擋塊：假設馬達已斷電、撞擊能量全由擋塊吸收、兩顆平均受力；沒有算馬達持續出力的推力、反覆撞擊的發熱與端板螺絲的強度。只有部分面積受壓時形狀係數是近似值，實際壓縮量會有出入
- 滑塊壽命、光軸下垂、聯軸器扭矩、垂直軸斷電防墜、零件干涉

單軸頁把負載當作壓在滑台正中央。每軌多個滑塊時假設滑台是剛體，負載平均、力矩依離中心的距離分配；滑台很長時會撓曲，實際上靠近負載的滑塊受力較大。這些是選型用的概算，不是強度證明。

雙軸平台另外計算：X 軸承載 Y 軸與負載後的推力與扭矩、重心偏移與加減速力矩下的滑塊壽命、Y 軸底座的下垂。有連動時，馬達要推動兩支 X 軸，另外檢查長皮帶拉力，或長軸的臨界轉速、扭轉與聯軸器扭矩；長皮帶的伸長沒有計算。連接板、直立板、腳座與螺絲的強度沒有計算；切削力只算入推力，沒有算入力矩。

三軸平台再計算：Z 軸的滑塊壽命，裝 Z 的軸承載 Z 之後的推力、扭矩與滑塊壽命（Z 在最高與最低都算），橫樑或懸臂的下垂（單柱另加立柱傾斜；X 獨立時是三角架的變形，含斜撐，加上 Y 底座被壓彎造成的傾斜）。安裝板、角板、腳板與螺絲的強度、軸的扭轉、接頭的變形沒有計算；切削力只算入推力，要銑削的機台請另外計算剛性。工件與刀具不在模型裡，不檢查它們的干涉。

## 尺寸來源

依型錄核對過：

- 滾珠螺桿：[TBI Motion 型錄](https://anaheimautomation.com/media/anaheim/files/manuals/forms/L011848_-_Catalog.pdf)（第 2-4 章，公式 1-4）、[SFU 尺寸表](https://anaheimautomation.com/media/anaheim/literature/manuals/linearcomponents/L010974%20-%20SFU%20Ball%20Screw%20Spec%20Sheet.pdf)
- 螺桿支撐座與軸端尺寸：TBI Motion [FK](https://anaheimautomation.com/media/anaheim/files/manuals/linearcomponents/L011176_-_TBI_Support_Unit_FK_Series.pdf)（負荷與轉速在[產品頁](https://anaheimautomation.com/linear-components/linear-component-accessories/ball-screw-support-units/tbi-bsc-su-fk/)）、[FF](https://anaheimautomation.com/linear-components/linear-component-accessories/ball-screw-support-units/tbi-bsc-su-ff/)
- T8 螺帽：[Handson MCH1178](https://handsontec.com/dataspecs/linear%20motion/T8-Copper-Nut.pdf)，含法蘭外側 1.5 mm 凸緣
- Tr 青銅法蘭螺帽：[Automotion L1331](https://www.automotioncomponents.co.uk/media/files/datasheet/l1331-flanged-bronze-nuts.pdf)，與 [TransDev FFR](https://www.transdev.co.uk/hardware/trapezoidal-lead-screws-nuts/trapezoidal-nut-specifications/trapezoidal-nut-type-ffr/) 相同（TransDev 的 Tr20／24 法蘭孔為 6.5，Automotion 為 7）；牙底徑：[DIN 103 螺紋表](https://amesweb.info/Screws/trapezoidal-thread-chart.aspx)
- GT2 2M 皮帶：[Handson HT-GT2-06](https://www.handsontec.com/dataspecs/gt2-belt-B.pdf)；張力、節線與最少齒數：[SDP/SI 手冊](https://sdp-si.com/D820/PDFS/Technical-Section.pdf)表 3、4、8
- GT3、HTD 皮帶斷面與標準長度：[Gates 型錄](https://docs.rs-online.com/426e/A700000007255720.pdf)；各寬度容許張力：[Gates 設計手冊](https://docs.rs-online.com/5016/0900766b8002d3b7.pdf) 90–91 頁（玻纖芯）
- S3M、S5M 皮帶斷面：[ZZR S3M](https://www.zzr-parts.com/timing-belt/open/s3m-pu-open/)、[S5M](https://www.zzr-parts.com/timing-belt/open/s5m-pu-open/)
- 線性滑軌 MGN、HGH：[HIWIN MG 2025](https://s3.amazonaws.com/www.motionusa.com/hiwin/2025/MG%20Series-2025.pdf)、[HG 系列](https://www.slideshare.net/slideshow/dre-linear-guide/50125925)
- SCS、SBR 軸承座：[SCS](https://www.phidgets.com/productfiles/LMN4200/LMN4200_0/Documentation/LMN4200_0_DataSheet.pdf)、[SBR](https://www.phidgets.com/productfiles/LMN4204/LMN4204_0/Documentation/LMN4204_0_DataSheet.pdf)
- SBR16／20／25／30 鋁支撐座（高度、底寬、孔距、孔徑、節距、頸部）：[SAIVS](https://saivsautomatic.com/linear-guides/sbr-series-linear-guide-158.html)、[LTC Bearing](https://www.ltcbearing.com/slide-unit-sbr-service)、[Vallder](https://vallder.com/product/sbr-a/)，共同列出的尺寸一致
- 直線軸承 LM-UU 的外徑與長度：[THK LM 型錄](https://cdn.shopify.com/s/files/1/0541/6638/8905/files/A700000007487608.pdf) A4-44 頁
- 梅花聯軸器：[KTR ROTEX GS 9–24](https://www.almotion.nl/wp-content/uploads/2022/07/Rotex_Almotion.pdf)
- 鋁擠型重量與慣性矩：[haluminium 20 系列](https://fabacademy.org/2021/labs/agrilab/students/antonio-anaya/files/week10/profile_alum_2020_datasheet.pdf)、[Ganter GN 10b](https://assets.berger-tools.co.uk/pdfs/Aluminium_Profile_Information.pdf)（30 槽 8、40／45 槽 10）、RS PRO [1](https://docs.rs-online.com/915c/A700000016255136.pdf)、[2](https://docs.rs-online.com/049f/A700000015511948.pdf)（45 槽 8）、[楠英 NM](https://irp.cdn-website.com/d71cabb9/files/uploaded/%E9%8B%81%E6%93%A0%E5%9E%8B%E6%8A%80%E8%A1%93%E8%B3%87%E6%96%99.pdf)（日規）；日規槽口與槽唇：[HellermannTyton 對照表](https://www.hellermanntyton.co.jp/library/dr/leaflet/aflm.pdf)
- 材料性質：[Miki Pulley 金屬性質表](https://www.mikipulley.co.jp/en/resources/selection-calculation-guide-physical-mechanical-properties-metals)；A6061-T6 降伏強度取自上述楠英資料
- 優力膠 90A 的壓縮曲線、形狀係數與容許壓縮量：[Boedeker 聚氨酯技術手冊](https://www.boedeker.com/Portals/0/Documents/Boedeker%20Plastics%20Polyurethane%20-%20Technical%20Guide.pdf)圖 3（從圖上讀值，誤差約 5–10 %）。[Gallagher](https://gallaghercorp.com/?p=135) 對頻繁動態壓縮的建議較嚴，每 3 秒一次以上時只到 15 %
- 馬達：MotionKing MK1301 與 34H2A 資料表、StepperOnline 圖面 A0842、Leadshine CS 型錄、台達 ASDA-A2R 型錄、安川 Σ-7 旋轉馬達手冊。轉速－扭矩曲線是從圖上讀的，誤差約 5 %

**下單或加工前請核對實物：**

- S3M／S5M 的節線與容許張力來自 MISUMI 型錄的搜尋摘要（網站不允許程式讀取原頁），已依其說明乘 1/2、2/3
- 滾珠螺桿牙底徑是估算
- FK／FF 支撐座：鎖緊螺帽的外徑是估計值；FF 內的軸承依孔徑與寬度推定為 608、6000、6002、6204；C 形扣環採 DIN 471。FK 內部的軸承沒有畫出來，軸承壽命也沒有計算
- 選「端板內裝軸承」時，螺桿兩端的軸頸、軸承與鎖緊螺帽是程式選的配置，不是型錄上的套件；Tr10 不車軸頸，螺桿直接穿過 6000ZZ 軸承並用固定環夾住
- SBR25 支撐座的橫向孔距：採三家相同的 35 mm，但 [VEVOR 說明書](https://d2v0huudrf11kh.cloudfront.net/vevor-center-goods/Linear_Guide_Rail_1683713889306_1683769089674.pdf)寫 40 mm，買前請確認
- 接合皮帶的容許拉力以一半估計，請以廠商資料為準
- 歐規 40 槽 8 的重量與慣性矩只來自 RS PRO 資料表的搜尋摘要，沒有讀到原文；40×80 的兩個慣性矩依大小判斷方向
- 鋁擠型斷面的內部形狀是近似的（用於外觀與干涉）；日規端面中心孔的大小、所有滑塊螺帽的長度沒有核對
- MISUMI／SUS 系的日規（30 槽 8、40 槽 10）沒有查到可靠的重量與慣性矩，沒有列入
- SS400 的密度與彈性係數、A5052 的彈性係數取一般值
- 剛性／切槽／膜片聯軸器、微動開關孔距、NEMA 24 法蘭厚度採常見尺寸
- 擋塊的直徑、長度與沉頭孔是程式依空位選的，沒有對應到廠商的公制現貨型號；買現成品請照實物輸入尺寸
- 尼龍的壓縮彈性係數（2760 N/mm²）與密度取自 [MC 907 資料表](https://www.polymershapes.com/wp-content/uploads/2020/04/Polymershapes_MitsubishiChemicalAdvancedMaterials_DataSheet-Nylatron-MC-907.pdf)的搜尋摘要，1 % 容許壓縮量是程式採用的值
- 皮帶輪的齒形是簡化的，不能直接拿去加工

## 檢查

`cargo test` 會產生數百種單軸、雙軸與三軸平台組合，檢查每個零件都是封閉實體，且滑台在中央與兩端時零件互不干涉。視窗裡也會對目前的設計做同樣的干涉檢查。

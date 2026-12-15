# JUSTMD 进度记录

JUSTMD 由 lianzy 的开源项目 FeatherMD（MIT）改写而来，从 v0.1.0 重新计版。前身项目的发布、商店与 CI 记录已删除；下面是改写阶段的记录，证据与限制按当时写下。

## 本地改动：文件夹侧栏

2026-11-30，本机 Windows 11 x64，Rust 1.100.1 MSVC Release。这部分是本地扩展，未发布。

- 新增 `src/folder.rs`：在后台线程递归列出一个文件夹中的文件与文件夹（文件只收 `.md/.markdown/.mdown/.mkd/.mkdn/.mdwn/.txt/.text/.log`），深度 12 层、单个名字 120 字符；隐藏项、符号链接/联接点不跟随。**所有（非隐藏）文件夹都会列出**，与资源管理器一致，即使其中没有可读文件；文件按每个目录 2000、总计 8000 个为限，文件夹 2000 个为限，超出只在状态行提示，不会让后面的文件夹消失。文件夹在前、文件在后，各自按名称（不区分大小写）排序。扫描沿用 epoch + 可取消闭包，与目录/查找 worker 相同。行计算是纯函数 `folder::rows`（折叠 + 多词筛选）。
- 条目超过 200 的列表默认折叠（先给出顶层结构），较小的目录仍全部展开；`set_folder` 完成后底部状态行显示文件总数，不再停留在“正在列出文件…”。
- 侧栏新增“目录 / 文件”两个标签：打开文件夹后切到“文件”，点击文件在同一窗口打开并保留列表与当前项高亮，文件夹行点击折叠；筛选框在该模式下筛选文件名（共享一个输入框，切换模式会清空）。拖入文件夹、`Ctrl+Shift+O`、文件 → 打开文件夹…、以及命令行把文件夹作为第一个参数都会进入该模式。文件夹选择用 `SHBrowseForFolderW`（`BIF_NEWDIALOGSTYLE`），只新增 `windows-sys` 的 `Win32_UI_Shell_Common` 特性，没有新依赖。
- 界面文字新增 10 条四语条目（含 `Ctrl+Shift+O` 后缀与 `{}` 占位符），`tests/i18n.rs` 的完整性测试通过。
- 欢迎页在“打开文档”右侧新增较轻的“打开文件夹 · Ctrl Shift O”按钮，下方提示改为“或拖入 .md / .txt / .log 文件或文件夹”，不再必须从羽毛图标的文件菜单进入。两个按钮按文字宽度计算并整体居中；实测 144 DPI（1620×1230 客户区）下中英文都完整显示。
- 验证：`cargo test` 151 项全部通过（新增 `tests/folder.rs` 的 5 项：排序/深度、折叠、筛选、深度上限与取消、扩展名与拒绝非目录）；`cargo fmt --check` 无差异；`cargo clippy --all-targets` 只剩既有的 1 条 `needless_range_loop`（在 `src/ui.rs`，1.100 新增的样式建议）。Release EXE 由 1,260,544 字节增至 **1,302,528 字节**。
- 图形验证（本机桌面，一个可见窗口，用进程内 `PrintWindow` 截图，未注入全局输入）：打开本仓库文件夹后侧栏列出 `docs` 及其子项；点击 `server.log` 后正文按日志渲染、当前行高亮、列表保留；点“目录”标签显示该日志的时间索引，点“文件”恢复文件树。**未能通过发送窗口消息向筛选框输入文字**（跨进程 SetFocus/WM_CHAR 不生效），筛选与折叠因此由 `folder::rows` 的单元测试覆盖，而不是 GUI 输入。
- 阅读区默认铺满侧栏以外的宽度（`Settings::wide` 默认改为 true，仅保留两侧共 80 逻辑像素边距）；菜单“宽屏阅读”仍可切回 840 定宽。实测 1620 物理像素宽客户区下正文左边界距侧栏约 55 像素。
- 点击正文或表格单元格中的图片可放大到整个窗口：按原图比例适配窗口，底部提示“点击关闭 · Esc”，点击任意处或按 Esc 关闭；放大期间隐藏原生筛选/查找输入框（子窗口会盖在自绘内容之上），关闭后恢复。实测 400×300 图片放大、Esc 复原均正常。
- “打开文件夹…”改为先弹出路径输入框（`src/ui/open_folder.rs`，自绘控件的模态对话）：预填当前已打开文件夹或当前文档所在目录，可直接粘贴/输入完整路径，Enter 打开、Esc 取消；路径指向文件时改为打开该文档；“浏览…”仍调用系统 `SHBrowseForFolderW`。对话框通过 `OPEN_FOLDER_PROMPT` 在 App 借用之外创建，客户区按 DPI 布局。实测：预填 `E:\master-study\MES\kg_mV_llm\MV`，点“打开”后侧栏切到文件列表并显示 7187 个文件。
- 修复表格内图片不显示的两个原因：`lay_out` 的图片预取原先只遍历块级 span，表格单元格里的图片从未排队解码，永远停在“正在载入”；表格排版 `layout_table` 也刻意只保留占位文字。现在 `shown_spans` 把单元格 span 一并预取，`measure` 返回图片、按列宽等比缩放（`CellPiece.picture`），表头/正文行按最高图片撑高，仍走同一套 `Run.picture` 绘制路径。用三列、每格 300×300 JPEG 的表格实测：三张图都正常绘制、行高与列宽正确。
- 实测一个真实项目（7219 个可读文件、12 个顶层文件夹）：完整列出 7183 个文件（差额为隐藏项与扩展名不符的文件），默认折叠后首屏同时看到 12 个文件夹与 3 个根目录 md；进程私有内存 6.92 MiB、工作集 19.99 MiB。
- 未验证：浅色皮肤与 125%/150% 缩放下标签与树的对齐；“打开文件夹…”的模态选择框未在桌面上弹出测试；网络盘、超长路径；关闭文件夹（当前只能切换标签或打开另一个文件夹）；未把上次打开的文件夹写入设置。

## 本地改动：去掉日语界面

2026-11-30，同机。这里的“日语”指第四列界面翻译，不是文档内容：UTF-8 / Shift-JIS 文件照常按旧编码读取。

- 翻译表由 `[zh-CN, zh-TW, en, ja]` 收窄为三列（363 行）；`Lang` 只剩三个变体。Windows 显示语言为日语时回退英文（`Lang::from_langid`），旧 `settings.ini` 中的 `language=ja` 现在按“跟随系统”解析，两者都有测试。
- 同步改动：设置 → 语言的列表、关于窗口的四份 README 检查、打包脚本（不再附带 README.ja.md 与 ja 截图）、商店清单资源语言、i18n / store 冒烟脚本的语言数组。
- 验证：`cargo test` 151 项通过（翻译表形状、占位符、快捷键与繁体误用简体字的检查都保留）；`cargo fmt --check` 无差异；`cargo clippy --all-targets` 仍只剩既有的 1 条 `needless_range_loop`。设置 → 语言页实测为 4 项：跟随系统（简体中文）、简体中文、繁體中文、English。
- 体积：Release EXE 1,302,528 → **1,280,512 字节**（−21.5 KiB），二进制中已不含“日本語”的 UTF-8 序列。**进程内存不会因静态翻译减少**：打开 README.md 实测私有内存 4.47 MiB、工作集 18.29 MiB，与移除前的 4.33 / 18.17 MiB 在同一波动范围。
- 未改动：README.ja.md 与 docs 下 `ja-*` 截图、示例文件仍留在仓库里（不再进入打包 ZIP）；日文 README 已不再随程序发布。

## 本地改动：数学公式排版

2026-11-30，同机，Rust 1.100.1 MSVC Release。本地扩展，未发布。此前程序完全没有公式支持：`$$…$$` 只是原文照抄，所以用户看到的“显示异常”是排版缺失。

- 新增 `src/math.rs`（纯逻辑，不依赖 windows）：解析 TeX 子集并输出 `Formula { width, ascent, descent, glyphs, rules }`，字形位置相对基线、向下为正。支持 `\frac/\dfrac/\tfrac`、`\sqrt[n]{}`、上下标（含 `\int/\sum/\prod/\bigcup/\bigcap` 的显示极限）、`\left…\right`（`()[]{}|`、`\langle/\rangle`、`\lvert/\rvert`、`\left.`）、希腊字母、常用运算符/关系/箭头/集合符号、`\mathcal/\mathscr/\mathbb`（映射到 Unicode 花体/黑板体）、`\operatorname/\mathrm/\mathbf/\mathsf/\mathtt/\text`，以及 `\, \: \; \! \quad \qquad` 间距。未知命令保留命令名，不丢内容。字号比例：一级上下标 0.7、二级 0.55。
- 显示公式：`markdown::math_block` 识别 `$$…$$` 与 `\[…\]`（单行或多行，未闭合则按普通文本）；新增 `Kind::Math`，`layout::math_rows` 按设备像素排版并居中，新增 `Row.math` 持有结果；`reading::paint_formula` 用 Cambria Math 逐个字形绘制，分数线/根号横线用矩形填充。排版失败（括号不配对）时回退为普通段落文本，不会消失。
- 行内公式：`$…$`、`\(…\)` 先由 `inline_math_pieces` 按 TeX 规则切分（`$5 and $6` 不误判），再用私有区标记替换后交给 pulldown-cmark，避免 TeX 里的 `_`、`*`、`{}` 被 Markdown 拆散；解析完把标记换回 `math::inline` 线性化结果（分数 `a/b`、根号 `√(x)`），Span 新增 `math` 标记，`FontKey` 对应新增 `math` 字段，行内数学因此也用 Cambria Math，`\mathcal D`、`\mathbb R` 不再显示方框。
- 调试中修掉的五个实质缺陷：`layout_row` 把 `grow()` 已经计入的宽度再加一次（每个原子右移且整式宽度翻倍）；Cambria Math 的 `TEXTMETRIC` 单元远高于字形（16 px 字号 ascent 50/descent 39），公式布局改用 0.8/0.2 em 的排版度量；公式排版与绘制都改用设备像素（144 DPI 下 `base` 由 16 变 24），`Fonts::math` 不再二次缩放；`paint_formula` 用 `TA_BASELINE` 直接以基线绘制，不再拿字体 ascent 反推 top；`\left…\right` 括号垂直居中的方向写反（整体偏高约 0.6 倍字号）。另修正 `math::inline` 中 `_j`、`_{…}` 结束后脚本级别不恢复的问题。
- 根号：字号按“被开方数高度 ÷ 0.75 em”计算，横线宽度覆盖被开方数并左接根号，不再出现巨大悬空的 √。
- 验证：`cargo test` 160 项全部通过（`src/math.rs` 新增 9 项：上下标与符号、分数线、根号横线、极限、括号缩放、未知命令、括号不配对、行内脚本级别、原子只前进一次）；`cargo fmt --check` 无差异；`cargo clippy --all-targets -- -D warnings` 通过（顺带修掉 `folder.rs` 的计数器循环与 `open_folder.rs` 的多余 unsafe/return）。Release EXE 1,280,512 → **1,346,560 字节**（+64.5 KiB）。
- 图形验证（本机桌面，一个可见窗口，`PrintWindow`，未注入全局输入；截图脚本先 `SetProcessDPIAware` 再取窗口，避免 150% 缩放下裁掉右半边）：用户原始公式 `μ_j=𝒟_j[∫_{𝒯_j} w_j(s)L_{j,s} ds], I_j=ψ_j(clip_{[0,1]}(μ_j+η_j))` 按积分、括号缩放、`\qquad` 间距排版并居中；`\sum_{i=1}^n`、`\frac{∂f}{∂t}`、`\sqrt{a^2+b^2}`、`\sqrt[3]{x}`、`\int_0^1 f(t)dt` 与行内 `$w_j(s)L_{j,s}$`、`$\alpha_i^2+\beta_{ij}$` 均正常。实测 144 DPI、1620×1230 客户区。
- 限制：`\begin{aligned}/cases` 不建表格，只按一行文本续排（`&`、`\\` 变空格）；`\hat/\tilde/\vec/\bar` 不画重音（`\bar/\overline` 走根号横线）；无 `\color`、无伸缩变体字形（括号靠放大字号）；行内公式是线性化文本，不是二维排版；浅色皮肤与其它 DPI 未逐一截图。

## 本地改动：公式补全与文件夹列表加固

2026-12-04，同机，Rust 1.100.1 MSVC。本地改动，未发布。先立评价指标与清单、在原代码上跑出基线，再改；指标、改前改后数字、盲区全部在根目录 `测试记录.md`。

- **崩溃**：公式里连续嵌套两万层 `{`、`\frac`、`\left(` 会让解析递归耗尽栈（1 MiB，同界面线程），而 `$$` 块能跨行收集到一页，一个异常文件即可让阅读器崩溃。现在 `src/math.rs` 有递归深度上限 `MAX_DEPTH = 48` 和公式字节上限 `MAX_TEX_BYTES = 16 KiB`，超限返回 `None`，显示公式回退为普通段落文本。`tests/math_depth.rs` 在 1 MiB 栈线程里复现（改前 `STATUS_STACK_OVERFLOW`）。
- **公式语法**：`\mathbb{R}` 原先画成 ℛ（字母表按大小写选，不按命令选）；`\bar/\overline` 画成根号；`\hat/\tilde/\vec` 被丢掉；`\boldsymbol/\bm/\textbf/\Big/\binom/\underbrace/\tag` 把命令名当文字漏出；`\begin{aligned|cases|pmatrix…}` 被压成一行；`\lim/\max` 的下限放在旁边；`\sin x` 粘连；`\left\lfloor` 括号消失。现在支持：十种重音（组合字符，由 Cambria Math 画）、粗体/斜体/花体/黑板体（含小写与数字）、`matrix/pmatrix/bmatrix/Bmatrix/vmatrix/Vmatrix/cases/aligned/align/gathered/array{lcr}` 真正按行列排版、`\binom`、`\underbrace/\overbrace`（横线加端点，不是花括号）、`\xrightarrow/\xleftarrow`、`\tag`、`\Big` 系列、命名算子的上下限（lim、max、min、sup、inf、det、gcd、Pr、argmax、argmin 与 `\operatorname*`）、`\left\lfloor/\lceil/\langle` 等定界符、约 60 个符号。仍是 `Formula` 的字形加矩形，没有新依赖。
- **带上下限的大算符**：上下限比符号宽时，盒子宽度原先仍取符号宽度，下限向左溢出、相邻两个求和的下限重叠；现在按三者最宽居中（回归测试 `wide_limits_widen_the_box_instead_of_spilling_out`）。
- **Markdown 里的公式**（`src/markdown.rs`）：`\(f(x)\)` 原先在第一个 `)` 处结束；行内代码里的 `$x^2$` 被排成公式；`\$` 不当转义；句中 `$$…$$`；`$$…$$ (1)` 后面的文字被丢掉；不带 `$$` 的 `\begin{align}` 不当作公式。均已改正，`tests/math_markdown.rs` 18 项覆盖。
- **文件夹列表**（`src/folder.rs`）：原先深度优先遍历，一个巨大文件夹会用光 2000 个文件夹的上限，后面的兄弟目录整枝消失；`node_modules`、`__pycache__`、`$RECYCLE.BIN`、`System Volume Information` 也被列出；隐藏/系统属性的项（Windows 不以点开头）被列出；`chapter10` 排在 `chapter2` 前。现在：广度优先发现、深度优先输出，每个文件夹最多列 `MAX_FOLDERS_PER_FOLDER = 1000` 个子文件夹，超限只在状态行提示；跳过上述四类目录和带隐藏/系统属性的项；名称按自然序（不区分大小写，数字串按数值）。`Entry`/`Listing`/`rows`/`scan` 对外接口不变，`readable` 与各上限常量不变。后台线程、可取消闭包、行为边界（深度 12、2000 文件/目录、8000 文件、2000 文件夹）保持。`tests/folder.rs` 由 5 项增至 11 项加 1 项被忽略的计时测试。
- 验证：`cargo fmt --check` 无差异；`cargo clippy --all-targets -- -D warnings` 通过；`cargo test` 173 项全部通过（改前 160）。Release EXE 1,346,560 → **1,375,744 字节**（+29,184，+2.17%，按预设范围属“一般”）。文件夹扫描合成树（3000 个依赖子目录 + 200 个文档目录）release 暖缓存 p50 58.4 → 37.8 ms，但**条目数 9601 → 7201，不是同条件对比**（现在只读依赖目录的前 1000 个，且 200 个文档目录不再被挤掉）。长公式（300 个 `\frac`）排版 p50 0.58 → 0.47 ms。
- 图形验证：只做了离屏渲染（真字体度量，GDI `TextOutW` 到内存位图），逐项看了重音、粗体、黑板体、极限、各类矩阵与 cases/aligned、嵌套矩阵、花括号标注、`\tag`。**没有在窗口里跑**（AGENTS.md 禁止在本机桌面自动运行 GUI 测试），所以公式在真实窗口里的选择、复制、缩放、不同 DPI 与皮肤未实测。
- 限制：`\widehat` 不随内容伸展；`\xrightarrow[下]{上}` 的下方参数被忽略；中文数字文件名不按自然序；行内公式仍是线性化文本（矩阵压成 `a b; c d` 形式），不是二维排版。上面“数学公式排版”一节里关于 `aligned/cases` 不建表格、`\hat/\tilde/\vec/\bar` 不画重音的限制已不再成立。

## 本地改动：图片内存优化（视口驻留）

2026-12-04，同机，Rust 1.100.1 MSVC。本地改动，未发布。指标、基线、改后数字、盲区在根目录 `测试记录.md` 第五节。

- **起因与原因**：用户反映列大文件夹（`MV`）占 100 MB 以上。实测文件夹列表本身很小（8439 项常驻堆 1.91 MiB，进程私有内存 4.9 MiB）；100 MB 以上来自“显示图片”开着时打开图片很多的 Markdown：130 图文档 163 MiB、53 图文档 84 MiB。原因在 `src/ui/pictures.rs`：当前页最多 64 张图全部解码并常驻、当前页的图永不释放，且每张画过的图另留一份显示尺寸位图，不计入上限。
- **改法**：软预算 `RESIDENT_BYTES` = 20 MiB（解码图 + 显示副本合计），硬上限 `CACHE_BYTES` = 160 MiB 不变。最近一次绘制画到的图（`shown == paint`）永不淘汰；屏外的本地图变为 `State::Dropped`，只丢像素、保留尺寸，版面不变，再画到时走插队队列（`URGENT_QUEUED` = 16）从磁盘重读，过期的重读会取消；网络图被淘汰就整个忘掉，不会自动重新联网（AGENTS.md：远程图片不得自动加载）；结果队列有上限（`RESULTS_QUEUED` = 4，带回压）；`receive()` 返回 `Arrived { layout, repaint }`，重读只触发重画不触发重排；`PAGE_IMAGES` 64 → 128，因为像素内存已被预算限住，不再需要靠拒绝图片来控内存（改前 95 张图的文档有 31 张被拒）。`reading.rs` 每次绘制开头调 `begin_paint()`；`ui.rs` 测试查询 `0x802a` 的 200–205 返回 census（就绪 / 已让出 / 排队 / 超限 / 内存 / 其他失败）。不引入新依赖，不动文件夹列表代码。
- **数字**（release、副屏、浅色 / 字号 18 / `images=true`）：130 图文档稳态 163.3 → 29.8 MiB；53 图文档 84.2 → 26.0 MiB；通读 130 图文档期间最大 164.3 → 37.6 MiB；`MV` 文件夹 4.9 → 约 5.0–5.4 MiB（噪声内）。跳页后图片补画 194–276 ms；改前被拒的图现在全部接受（`limit=0`）。
- **验证**：`cargo fmt --check` 无差异；`cargo clippy --all-targets -- -D warnings` 通过；`cargo test --no-fail-fast` 180 项通过。副屏（`-SecondaryMonitor`，零越界）通过 `image-smoke`（新增“16 张 1000×1000 大图”一节）、`ui-smoke`、`table-smoke`、`navigation-smoke`、`formats-smoke`（浅 / 深）、`outline-smoke`（浅 / 深）、`typography-smoke`、`settings-smoke`、`about-smoke`、`i18n-smoke`。`editor-smoke` 未跑。`update-smoke` 失败（“Badge stayed after an up-to-date manual check”），在 2026-11-30 的旧 EXE 上同样失败，非本次改动引起，未处理。
- **脚本修正**：`scripts/image-smoke.ps1` 第 272 行断言过期（非链接图片命中为 4），已改；`scripts/i18n-smoke.ps1` 去掉多余 BOM，实时语言切换循环按现有语言数。
- **打包**：release exe（MSVC、静态 CRT）1,376,768 字节，复制到被忽略的 `dist\FeatherMD.exe`，SHA-256 在 `dist\SHA256SUMS.txt`。另有 `packaging/deb/`（`build-deb.py`、启动脚本、`.desktop`、`control.in`）：只是把 Windows exe 装到 `/opt/feathermd/` 并用 Wine 运行的 `feathermd-wine` deb，不是原生 Linux 版；只验证了包结构与启动脚本逻辑，没有在 Ubuntu / Wine 里装过或运行过。详见 `测试记录.md`。
- **限制**：往回滚到已让出像素的图有约 0.2–0.3 秒空白再补画；M8–M10 是“好”不是“优秀”（一屏大图本身就占约 25 MiB）；测试设置（字号 18、96 DPI）与用户本机（字号 20、系统缩放）不同，绝对值会略有差别；隐藏测试窗口靠截图驱动绘制；新增单元测试用到新接口，无法在旧代码上变红，改前证据是基线数字。

## 本地改动：文档里的本地链接（未经窗口实测）

2026-12-15，本地改动，未发布。指标与用例在 `测试记录.md` 第六节。

- **行为**：点击指向 Markdown / 文本 / 日志文件（同文件夹树能读的扩展名）的链接，在阅读器里打开；`文件.md#标题` 打开后跳到该标题；同一文件的链接只跳标题；Backspace 返回上一篇的原位置（最多 32 层，打开别的文档或另开文件时清空，F5 不清）。其余本地目标（exe、bat、lnk、html、图片、共享、设备名、流、`file://别的机器`）不打开，状态栏提示；http/https 仍先确认再交给浏览器。路径只读，不经系统执行，符合 AGENTS.md。
- **实现**：`src/image.rs` 把解析拆成 `locate`（图片和文档共用路径规则）、`resolve`（图片）、`resolve_document`、`fragment`；`src/ui.rs` 新增 `follow_local_link`、`go_back`、`link_history`、`keep_history`；点击前对本地盘（固定/可移动/内存盘）用一次元数据检查文件是否存在，缺失只在状态栏说明，不清空当前页；网络盘不预检，避免卡 UI 线程。新增文案三条（简/繁/英）。
- **验证**：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；`cargo test` 183 项通过（新增 `tests/document_links.rs` 3 项）。新增 `scripts/link-smoke.ps1`（点击四种链接、Backspace、标题跳转）——**尚未运行**：AGENTS.md 要求运行 GUI 测试前要有当次的明确许可。
- **限制**：Backspace 只有在阅读区有焦点时有效（Find 框里是删字）；没有鼠标侧键返回；相对路径以当前文档所在文件夹为基准，文档在网络共享上则拒绝；链接目标是不带扩展名或其他类型的文件时只提示，不尝试用系统打开。

## 本地改动：资源管理器式文件夹选择器与圆角图标（未经窗口实测）

2026-12-15，本地改动，未发布。指标与结果在 `测试记录.md` 第七节。

- **文件夹选择器**：`src/ui/open_folder.rs` 的 `show` 先调系统 `IFileOpenDialog`（`FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST`，手写 COM 虚表调用，没有加依赖；`SHCreateItemFromParsingName` 设初始文件夹），选中后用 `SIGDN_FILESYSPATH` 取路径；取消返回 None；创建或设置失败才显示原来的路径输入框（里面的“浏览”仍是旧树形选择器）。AGENTS.md 没有限制这个。
- **图标**：`assets/app.ico` 重画为圆角方块（渐变青色，白色 F），16–256 七个尺寸，PNG 压缩；旧图标备份不在项目里。
- **验证**：fmt、clippy、`cargo test` 183 项通过；图标逐尺寸读出四角透明、从构建出的 exe 取图标同样透明。**选择器没有在窗口里运行过**（模态系统窗口，需要许可），虚表下标（Show=3、SetOptions=9、GetOptions=10、SetFolder=12、SetTitle=17、GetResult=20、IShellItem::GetDisplayName=5）按 SDK 头文件顺序写，未实测。
- **限制**：一个对话框只能选文件夹或只能选文件（系统限制），所以“打开文件”仍是 Ctrl+O 的原对话框；选中库、“此电脑”之类没有文件系统路径的项会退回路径框。

## 本地改动：改名 JUSTMD 与新图标

2026-12-15，本地改动，未发布。指标与结果在 `测试记录.md` 第八节。

- **范围**：改用户可见的名字（窗口标题、关于、设置、菜单、右键打开方式的显示名、exe 版本资源 `app.rc`/`app.manifest`、欢迎页字标、README×3、docs、发布包名 `JUSTMD.exe`）；不改内部标识：窗口类名、`FeatherMD.ini`、`%AppData%\FeatherMD`、注册表键、更新源与仓库地址、Store 标识、环境变量、crate 与 `feathermd.exe` 构建产物名。
- **图标**：白色圆角底加荧光绿“J”，7 个尺寸；标题栏与关于里的矢量标记（`smooth::FEATHER`，常量名没改）也换成“J”。
- **截图**：只重拍了 11/38 张（96 DPI，1080×820），其余仍是旧名字旧图标；缺的要在 125% 缩放的显示器上用 `store-listing-capture.ps1`/各烟测脚本重拍。
- **验证**：副屏烟测 12 项全过（link、about、i18n、settings、ui、typography、table、navigation、scrollbar、image、outline、formats），零越界；fmt、clippy、test 183 项通过。以后副屏烟测不必再征得许可（用户 2026-12-15 的长期许可，仍只用 `-SecondaryMonitor`）。
- **限制**：欢迎页字标曾漏改（带空格），说明按名字搜索要同时搜空格、大小写变体；README 与 demo 仍写“日本語界面”（日语界面已去掉，旧错误）；deb 包改名为 `justmd-wine`，仍只验证了结构。

## JUSTMD v0.1.0：独立项目、去掉更新检查、新配色

2026-12-15。指标与结果见 `测试记录.md` 第九节。

- **来源**：由 lianzy 的开源项目 FeatherMD（MIT）改写而来，README 顶部与末尾、关于窗口、LICENSE 保留署名；版本从 v0.1.0 重新计；本文件更早的条目属于前身项目（v0.1.x）。
- **删除**：更新检查（`update.rs`、`updater.rs`、设置页、菜单、计时器、设置字段、测试、`update-smoke`、`update_server`）；GitHub 与赞赏链接；`.github/` 工作流。程序现在唯一的联网是逐张确认的网络图片。
- **界面**：默认浅色（纯白页）与深色（近黑底、亮绿强调）；设置页“更新”换成“隐私”页。其他皮肤不变。
- **验证**：fmt、clippy、174 项测试；副屏烟测 20 项全过。限制：Store 打包与 WACK 脚本未再验证；editor-smoke 未跑；只看了 100% 缩放；deb 仍只验证结构。

## Guardrails

- 不要用热缓存解析的测量去声称冷启动、任意大小即时显示或完整 CommonMark。
- 记录要写明：测的是热缓存解析、GUI 首次排版、真实文件还是稀疏文件。

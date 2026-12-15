# JUSTMD 隐私说明 / Privacy Notice

生效日期 / Effective: 2026-12-15（v0.1）。

## 中文

**本机文件与设置。** JUSTMD 是只读 Markdown 阅读器。它在你的电脑上读取所选文档，不上传文档、设置或文件列表。没有账户、广告、分析遥测或自动崩溃上报。“编辑”只把当前文件路径交给你选择的外部编辑器，该编辑器的行为由它自己负责。

设置保存在本机 INI 文件中（语言、外观、阅读字体、你选择的编辑器路径等）：优先使用 EXE 旁已有的 `JUSTMD.ini`，否则使用 `%APPDATA%\JUSTMD\settings.ini`（首次启动会把前身名字 FeatherMD 的同类文件复制过来，原文件不改动）。商店版使用该包的 `LocalState\settings.ini`。退出应用后删除对应 INI 即可重置。

**不检查更新。** JUSTMD 不会联网检查、下载或安装更新。

**图片。** 本机图片自动显示默认关闭。网络图片永远不自动加载：只有你点击占位文字并确认具体地址后，应用才向该地址发出一次匿名请求。网站及网络服务提供者可获得你的 IP 地址、完整图片路径与查询参数，以及含 JUSTMD 版本号的 User-Agent。HTTPS 使用系统证书验证；**HTTP 不加密**。请求不发送 Cookie、身份验证信息或 Referer，不跟随重定向。图片只缓存在有界内存中，不写入磁盘；F5、重新打开文档或退出会清除缓存与授权。

**外部链接。** 打开外部 HTTP(S) 链接前会征求确认，再交给默认浏览器；浏览器可能使用自己的 Cookie 和登录账户。指向本机其他 Markdown、文本或日志文件的链接在阅读器内只读打开，其他本机目标一律拒绝，不经系统执行。

**商店版。** 安装和更新由 Microsoft Store 管理，适用 Microsoft 的隐私声明。

## English

**Local documents and settings.** JUSTMD is a read-only Markdown viewer. It reads the documents you choose on your own computer and does not upload documents, settings or file lists. There are no accounts, ads, analytics telemetry or automatic crash reports. "Edit" only passes the current file path to the editor you chose, whose behaviour is its own.

Settings live in a local INI file (language, appearance, reading font, your editor path and so on): an existing `JUSTMD.ini` beside the EXE if there is one, otherwise `%APPDATA%\JUSTMD\settings.ini` (on first start a file of the former name FeatherMD is copied over; the original is left untouched). The Store edition uses the package's `LocalState\settings.ini`. Close the app and delete the INI to reset.

**No update checks.** JUSTMD never checks for, downloads or installs updates over the network.

**Images.** Automatic local images are off by default. Web images never load automatically: only after you click a placeholder and confirm its exact URL does the app make one anonymous request to it. The site and network providers can see your IP address, the full image path and query, and a User-Agent with the JUSTMD version. HTTPS uses the system's certificate validation; **HTTP is not encrypted**. Requests send no cookies, credentials or Referer and follow no redirects. Images stay in bounded memory, are never written to disk, and are cleared by F5, reopening a document or exiting.

**External links.** Opening an external HTTP(S) link asks you first, then hands it to your default browser, which may use its own cookies and signed-in accounts. A link to another Markdown, text or log file opens read-only inside the reader; every other local target is refused and never executed by the system.

**Store edition.** Installation and updates are handled by the Microsoft Store under Microsoft's privacy statement.

## 第三方政策 / Third-party policies

- [Microsoft Privacy Statement](https://privacy.microsoft.com/privacystatement)
- Image hosts and browsers: check the specific service you use.

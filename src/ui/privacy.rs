//! Offline privacy notice: viewing it does not make a network request.
use super::*;

pub(super) unsafe fn show(owner: HWND) {
    let mut paragraphs = vec![
        tr("JUSTMD 隐私说明 · 2026-12-15"),
        tr("文档在本机读取，不上传文档或设置；没有账户、广告、遥测或崩溃上报。设置仅保存在本机。"),
        tr(
            "网络图片仅在你逐张确认后请求。网站会收到 IP、图片地址（含查询参数）及应用版本；HTTP 地址不加密。",
        ),
        tr(
            "图片不发送 Cookie 或登录信息，仅缓存在内存中。F5、重新打开文档或退出会清除缓存与授权。",
        ),
    ];
    paragraphs.push(if distribution::store() {
        tr("商店版由 Microsoft Store 管理安装与更新。商店的数据处理适用 Microsoft 隐私政策。")
    } else {
        tr("本程序不检查更新，不下载或安装任何内容。")
    });
    paragraphs.push(tr("外部链接经确认后交给浏览器；第三方网站适用各自的隐私政策。完整说明随包提供于 docs/PRIVACY.md。"));
    unsafe {
        MessageBoxW(
            owner,
            w(&paragraphs.join("\n\n")).as_ptr(),
            w(tr("隐私说明…")).as_ptr(),
            MB_OK,
        );
    }
}

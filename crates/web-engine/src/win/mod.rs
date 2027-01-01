//! WebView2.
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
#[allow(dead_code)]
fn probe(v: &ICoreWebView2) -> windows::core::Result<()> {
    unsafe { v.Stop() }
}

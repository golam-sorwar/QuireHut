//! WKWebView.
use objc2_web_kit::WKWebView;
#[allow(dead_code)]
fn probe(v: &WKWebView) {
    unsafe { v.stopLoading() }
}

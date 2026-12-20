// The WebKit overlay owns input. AppKit only receives surface geometry in CSS pixels.
#[tauri::command]
pub async fn layer_glass(window: tauri::WebviewWindow, width: f64, frames: Vec<[f64; 5]>) -> bool {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, width, frames);
        false
    }
    #[cfg(target_os = "macos")]
    {
        if width <= 0.0 || frames.len() > 20 {
            return false;
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        if window
            .with_webview(move |webview| {
                extern "C" {
                    fn underleaf_glass(
                        view: *mut std::ffi::c_void,
                        width: f64,
                        frames: *const [f64; 5],
                        count: usize,
                    ) -> bool;
                }
                // SAFETY: Tauri runs this closure on the main thread. Both the WKWebView
                // and the contiguous frame buffer live through the synchronous call.
                let ok = unsafe {
                    underleaf_glass(webview.inner(), width, frames.as_ptr(), frames.len())
                };
                let _ = tx.send(ok);
            })
            .is_err()
        {
            return false;
        }
        rx.await.unwrap_or(false)
    }
}

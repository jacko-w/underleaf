type Frame = [f64; 5];

// Extend only the glass towards the panel. Bury the inner rounded end in
// the panel so AppKit blends two shoulders instead of pinching a narrow gap.
#[cfg(any(target_os = "macos", test))]
fn join_shortcut([dot, panel]: &mut [Frame; 2]) {
    let [x, _, width, _, _] = *panel;
    if width <= 0.0 {
        return;
    }
    let center = dot[0] + dot[2] / 2.0;
    let reach = (dot[2] / 2.0 + 9.0).min(width);
    if x >= center {
        dot[2] += (x - center).min(reach);
    } else if x + width <= center {
        let extension = (center - x - width).min(reach);
        dot[0] -= extension;
        dot[2] += extension;
    }
}

// The WebKit overlay owns input. AppKit only receives surface geometry in CSS pixels.
#[tauri::command]
pub async fn layer_glass(
    window: tauri::WebviewWindow,
    width: f64,
    groups: Vec<[Frame; 2]>,
) -> bool {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, width, groups);
        false
    }
    #[cfg(target_os = "macos")]
    {
        if width <= 0.0 || groups.len() > 20 {
            return false;
        }
        let mut groups = groups;
        groups.iter_mut().for_each(join_shortcut);
        let (tx, rx) = tokio::sync::oneshot::channel();
        if window
            .with_webview(move |webview| {
                extern "C" {
                    fn underleaf_glass(
                        view: *mut std::ffi::c_void,
                        width: f64,
                        groups: *const [[f64; 5]; 2],
                        count: usize,
                    ) -> bool;
                }
                // SAFETY: Tauri runs this closure on the main thread. Both the WKWebView
                // and the contiguous group buffer live through the synchronous call.
                let ok = unsafe {
                    underleaf_glass(webview.inner(), width, groups.as_ptr(), groups.len())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_keeps_the_outer_semicircle_in_place_on_either_side() {
        let dot = [79., 50., 42., 42., 21.];
        let mut right = [dot, [130., 0., 300., 400., 24.]];
        let mut left = [dot, [-230., 0., 300., 400., 24.]];
        join_shortcut(&mut right);
        join_shortcut(&mut left);
        assert_eq!(right[0], [79., 50., 72., 42., 21.]);
        assert_eq!(left[0], [49., 50., 72., 42., 21.]);

        let mut closed = [dot, [0.; 5]];
        join_shortcut(&mut closed);
        assert_eq!(closed[0], dot);
    }
}

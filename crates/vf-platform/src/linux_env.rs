const KEYS: [&str; 2] = ["WEBKIT_DMABUF_RENDERER_FORCE_SHM", "WEBKIT_DISABLE_DMABUF_RENDERER"];

/// WebKitGTK renderer policy (research 03 §9.1). Call first in `main`, before any thread or GTK init.
/// WebKitGTK >= 2.54 gets `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1`, older gets `WEBKIT_DISABLE_DMABUF_RENDERER=1`.
/// A value the user already set for either variable is left alone.
pub fn apply() {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: these return constants of the linked library and need no GTK init.
        let version =
            unsafe { (webkit2gtk_sys::webkit_get_major_version(), webkit2gtk_sys::webkit_get_minor_version()) };
        if let Some(key) = policy(version, |k| std::env::var_os(k).is_some()) {
            // SAFETY: called from `main` before any other thread exists.
            unsafe { std::env::set_var(key, "1") };
        }
    }
}

/// The variable to set to `1`, or `None` when the user already set one of them.
pub fn policy(webkit: (u32, u32), is_set: impl Fn(&str) -> bool) -> Option<&'static str> {
    if KEYS.iter().any(|k| is_set(k)) {
        return None;
    }
    Some(if webkit >= (2, 54) { KEYS[0] } else { KEYS[1] })
}

#[cfg(test)]
mod tests {
    use super::policy;

    #[test]
    fn new_webkit_forces_shm() {
        assert_eq!(policy((2, 54), |_| false), Some("WEBKIT_DMABUF_RENDERER_FORCE_SHM"));
        assert_eq!(policy((3, 0), |_| false), Some("WEBKIT_DMABUF_RENDERER_FORCE_SHM"));
    }

    #[test]
    fn old_webkit_disables_dmabuf() {
        assert_eq!(policy((2, 52), |_| false), Some("WEBKIT_DISABLE_DMABUF_RENDERER"));
    }

    #[test]
    fn user_values_win() {
        assert_eq!(policy((2, 54), |k| k == "WEBKIT_DISABLE_DMABUF_RENDERER"), None);
        assert_eq!(policy((2, 40), |k| k == "WEBKIT_DMABUF_RENDERER_FORCE_SHM"), None);
    }
}

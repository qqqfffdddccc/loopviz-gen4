//! Настройка WebKitGTK на Linux до создания окна.
//!
//! 1. Оконный бэкенд. WebKitGTK 2.54 на Wayland перестаёт перерисовывать интерфейс LoopViz, если окно
//!    свернули или перекрыли (диалогом выбора файла, другим окном): JavaScript работает, WebGL-превью
//!    обновляется, а кнопки и надписи остаются со старого кадра, и клики попадают мимо картинки.
//!    Через XWayland этой ошибки нет, а превью даже плавнее (около 45-49 к/с против 36 на Wayland).
//!    Поэтому в сеансе Wayland приложение по умолчанию запускается через XWayland.
//! 2. Вывод через DMA-BUF. С проприетарным драйвером NVIDIA WebKit не может выделить буфер
//!    («Failed to create GBM buffer … Invalid argument»), и окно остаётся пустым. Без DMA-BUF окно
//!    работает везде, а под XWayland FPS превью не падает (на Intel UHD около 48 к/с с ним и 44 без).
//!
//! Явно заданные `GDK_BACKEND` и `WEBKIT_DISABLE_DMABUF_RENDERER` не трогаем.

const GDK_BACKEND: &str = "GDK_BACKEND";
const DISABLE_DMABUF: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";

fn is_set(value: Option<&str>) -> bool {
    value.is_some_and(|v| !v.is_empty())
}

/// true, если стоит выбрать X11: бэкенд не задан явно, сеанс Wayland и XWayland доступен (есть DISPLAY).
fn prefer_x11(gdk_backend: Option<&str>, wayland_display: Option<&str>, x_display: Option<&str>) -> bool {
    !is_set(gdk_backend) && is_set(wayland_display) && is_set(x_display)
}

/// true, если DMA-BUF нужно отключить: переменную никто не задал явно (даже значением 0).
fn disable_dmabuf(current: Option<&str>) -> bool {
    current.is_none()
}

/// Вызывать до создания окна, пока в процессе один поток.
pub fn configure_webkit() {
    if !cfg!(target_os = "linux") {
        return;
    }
    let var = |name: &str| std::env::var(name).ok();
    if prefer_x11(var(GDK_BACKEND).as_deref(), var("WAYLAND_DISPLAY").as_deref(), var("DISPLAY").as_deref()) {
        std::env::set_var(GDK_BACKEND, "x11");
    }
    if disable_dmabuf(var(DISABLE_DMABUF).as_deref()) {
        std::env::set_var(DISABLE_DMABUF, "1");
    }
}

#[cfg(test)]
mod tests {
    use super::{disable_dmabuf, prefer_x11};

    #[test]
    fn wayland_session_with_xwayland_switches_to_x11() {
        assert!(prefer_x11(None, Some("wayland-1"), Some(":0")));
        assert!(prefer_x11(Some(""), Some("wayland-1"), Some(":1")));
    }

    #[test]
    fn explicit_backend_is_respected() {
        assert!(!prefer_x11(Some("wayland"), Some("wayland-1"), Some(":0")));
        assert!(!prefer_x11(Some("x11"), Some("wayland-1"), Some(":0")));
    }

    #[test]
    fn no_xwayland_or_plain_x11_session_changes_nothing() {
        assert!(!prefer_x11(None, Some("wayland-1"), None), "без XWayland остаёмся на Wayland");
        assert!(!prefer_x11(None, None, Some(":0")), "в сеансе X11 GTK и так выберет X11");
        assert!(!prefer_x11(None, None, None));
    }

    #[test]
    fn dmabuf_is_disabled_unless_the_user_chose_otherwise() {
        assert!(disable_dmabuf(None));
        assert!(!disable_dmabuf(Some("0")), "WEBKIT_DISABLE_DMABUF_RENDERER=0 возвращает DMA-BUF");
        assert!(!disable_dmabuf(Some("1")));
    }
}

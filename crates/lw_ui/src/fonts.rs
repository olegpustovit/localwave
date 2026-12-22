//! Fallback faces for scripts the bundled fonts lack. Apple's come from the system cascade inside pxui.
//! pxui has no Linux provider, so fontconfig names a fixed set of faces, loaded once per process. The
//! interface and the catalog worker must hold the same faces, or prepared widths would not match.

/// Enables fallback for the interface, before its first frame.
pub fn enable(ui: &mut pxui::Ui) -> Result<(), pxui::Error> {
    #[cfg(not(target_os = "linux"))]
    return ui.text_service().enable_system_fonts();
    #[cfg(target_os = "linux")]
    {
        let mut text = ui.text_service();
        for face in linux::faces() {
            // A face pxui refuses (over 32 MiB, unreadable) leaves its script without glyphs.
            let _ = text.add_static_font(face);
        }
        Ok(())
    }
}

/// The catalog worker's measuring service: the bundled fonts and the same fallback.
pub(crate) fn measuring() -> Result<pxui::Text, pxui::Error> {
    let mut text = pxui::Text::new(&[crate::FONT, crate::MONO])?;
    #[cfg(not(target_os = "linux"))]
    text.enable_system_fonts()?;
    #[cfg(target_os = "linux")]
    for face in linux::faces() {
        // shortcut: copies the faces for each prepared catalog; share them once pxui::Text takes static fonts.
        let _ = text.add_font(face);
    }
    Ok(text)
}

#[cfg(target_os = "linux")]
mod linux {
    use std::process::{Command, Stdio};
    use std::sync::OnceLock;

    /// shortcut: one face for each common script; drop this list once pxui resolves missing clusters on Linux.
    const PATTERNS: [&str; 13] = [
        "sans",
        "sans:lang=ja",
        "sans:lang=ko",
        "sans:lang=zh-cn",
        "sans:lang=ar",
        "sans:lang=he",
        "sans:lang=th",
        "sans:lang=hi",
        "sans:lang=bn",
        "sans:lang=ta",
        "sans:lang=ka",
        "sans:lang=hy",
        "sans:charset=1f3b5:color=false",
    ];

    pub fn faces() -> &'static [&'static [u8]] {
        static FACES: OnceLock<Vec<&'static [u8]>> = OnceLock::new();
        FACES.get_or_init(|| {
            let queries: Vec<_> = PATTERNS
                .iter()
                .filter_map(|pattern| {
                    Command::new("fc-match")
                        .args(["-f", "%{file}", pattern])
                        .stdin(Stdio::null())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::null())
                        .spawn()
                        .ok()
                })
                .collect();
            let mut paths = Vec::new();
            for query in queries {
                if let Ok(output) = query.wait_with_output()
                    && let Ok(path) = String::from_utf8(output.stdout)
                    && !path.is_empty()
                    && !paths.contains(&path)
                {
                    paths.push(path);
                }
            }
            paths
                .iter()
                .filter_map(|path| std::fs::read(path).ok())
                .map(|bytes| &*bytes.leak())
                .collect()
        })
    }

    #[cfg(test)]
    #[test]
    fn scripts_outside_the_bundled_fonts_measure_the_same_in_both_services() {
        if faces().is_empty() {
            println!("RAYS_TEST_SKIP: fontconfig is not installed");
            return;
        }
        let mut ui = crate::test_ui(pxui::Platform::Other, None, &[crate::FONT, crate::MONO]);
        super::enable(&mut ui).unwrap();
        let style = ui.resolve(&pxui::Label::BODY);
        let mut worker = super::measuring().unwrap();
        let mut bundled = pxui::Text::new(&[crate::FONT, crate::MONO]).unwrap();
        for text in ["音楽", "음악", "موسيقى", "संगीत"] {
            let width = worker.width(text, &style, 0.0).unwrap();
            assert_ne!(
                width,
                bundled.width(text, &style, 0.0).unwrap(),
                "{text} still measures missing glyphs"
            );
            assert_eq!(
                width,
                ui.text_service()
                    .measure(text, pxui::Label::BODY, None)
                    .unwrap()
                    .width,
                "{text}"
            );
        }
    }
}

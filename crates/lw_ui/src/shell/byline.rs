//! The title wraps intrinsically. The byline uses a 15-point strut and baseline-aligned padded
//! 14-point links, trims leading wrapped whitespace and measures only inside its retained metadata
//! view. Natural/constrained measurement identities differ by width. Preserve accessible
//! artist/album routing, empty-line height and native 100/279/400-point fitting references.
//!
use super::*;

// Swift's PlayerBylineFlow uses a 15pt strut and aligns padded 14pt links by baseline.
fn positions(width: f32, sizes: [(f32, f32); 5]) -> ([Rect; 5], f32) {
    let baselines = [16.0, 15.0, 14.0, 15.0, 16.0];
    let mut result = [Rect::default(); 5];
    let (mut x, mut y, mut ascent, mut descent) = (0.0, 0.0, 15.0f32, 6.0f32);
    let mut start = 0;
    for index in 0..=5 {
        if index == 5 || (x > 0.0 && x + sizes[index].0 > width) {
            for item in start..index {
                result[item].y += y + ascent - baselines[item];
            }
            y += ascent + descent;
            (x, ascent, descent) = (0.0, 15.0, 6.0);
            start = index;
        }
        if index == 5 {
            break;
        }
        if x == 0.0 && matches!(index, 1 | 3) {
            start = index + 1;
            continue;
        }
        let (w, h) = sizes[index];
        result[index] = Rect { x, y: 0.0, w, h };
        x += w;
        ascent = ascent.max(baselines[index]);
        descent = descent.max(h - baselines[index]);
    }
    (result, y)
}

pub(super) fn draw(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    width: f32,
    intent: &mut Option<Intent>,
) {
    let values = [player.artist, " ", "—", " ", player.album];
    const NAME_LINE: f32 = 19.6;
    const SPACE_LINE: f32 = 21.0;
    const NAME: Label = Label::BODY.line_height(NAME_LINE).wrap_spaces();
    const SPACE: Label = Label::BODY.size(15.0).line_height(SPACE_LINE).wrap_spaces();
    let labels =
        std::array::from_fn::<_, 5, _>(|index| if matches!(index, 1 | 3) { SPACE } else { NAME });
    let density = ui.density();
    let sizes = std::array::from_fn(|index| {
        let service = &mut ui.text_service();
        let natural = service.measure(values[index], labels[index], None).unwrap();
        let metrics = if natural.width > width {
            service
                .measure(values[index], labels[index], Some(width))
                .unwrap()
        } else {
            natural
        };
        let padding = if matches!(index, 0 | 4) { 2.0 } else { 0.0 };
        (
            ((metrics.width * density).ceil() / density).min(width),
            if matches!(index, 1 | 3) {
                SPACE_LINE
            } else {
                NAME_LINE
            } * metrics.lines.max(1) as f32
                + padding,
        )
    });
    let (rects, height) = positions(width, sizes);
    ui.column(Node::column().w_px(width).h_px(height), |ui| {
        for index in [0, 2, 4] {
            let rect = rects[index];
            let link = index != 2;
            let key = ["artist", "space-one", "separator", "space-two", "album"][index];
            let node = Node::column()
                .w_px(rect.w)
                .h_px(rect.h)
                .role(if link { Role::Button } else { Role::Label })
                .at(rect.x, rect.y)
                .inset(Edges::ZERO.t(if link { 2.0 } else { 0.0 }))
                .look(SECONDARY_TEXT);
            // Only the artist and album are links; the separator is a plain label. D7: pxui has no inline link in wrapped text
            // (G11, deferred past 2.0), so each link is a pressable at its wrapped position (allowlisted in api_conformance).
            let (handle, clicked) = if link {
                let node = ui.pressable(key, node, &PLAIN, |_, _| {});
                (node.handle, node.clicked)
            } else {
                (ui.node(key, node), false)
            };
            ui.text_line_box(&handle, values[index], labels[index], &[])
                .unwrap();
            if clicked {
                let route = player.current_id.and_then(|id| {
                    let row = catalog.row(catalog.row_index(id)?);
                    let matches = if index == 0 {
                        row.artist == player.artist
                    } else {
                        row.album == player.album
                    };
                    if !matches {
                        return None;
                    }
                    catalog
                        .byline_routes(id)
                        .map(|routes| routes[usize::from(index == 4)])
                });
                if let Some(route) = route {
                    *intent = Some(Intent::Navigate(route));
                }
            }
        }
    });
}

/// The Now Playing byline uses the same prepared links as browser rows.
pub(super) fn single(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    width: f32,
    style: Label,
    show_album: bool,
    intent: &mut Option<Intent>,
) {
    if let Some(row) = player.current_id.and_then(|id| catalog.row_index(id))
        && credit_pieces(
            ui,
            catalog,
            row,
            width,
            style.color(SECONDARY),
            show_album.then_some((" — ", player.album)),
            None,
            true,
            intent,
        )
    {
        return;
    }
    draw(ui, player, catalog, width, intent);
}

/// The prepared credit's text pieces fit on a single line, with a separate link for each artist.
#[allow(clippy::too_many_arguments)]
pub(in crate::shell) fn song_credits(
    ui: &mut Ui,
    catalog: &Catalog,
    row: usize,
    width: f32,
    style: Label,
    album: Option<&str>,
    tow: &library_tow::Tow,
    intent: &mut Option<Intent>,
) -> bool {
    credit_pieces(
        ui,
        catalog,
        row,
        width,
        style,
        album.map(|name| (" · ", name)),
        Some(tow),
        false,
        intent,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn credit_pieces(
    ui: &mut Ui,
    catalog: &Catalog,
    row: usize,
    width: f32,
    style: Label,
    album: Option<(&str, &str)>,
    tow: Option<&library_tow::Tow>,
    underline: bool,
    intent: &mut Option<Intent>,
) -> bool {
    let Some(credit) = catalog.song_credit_lines.get(row) else {
        return false;
    };
    if credit.runs().next().is_none() {
        return false;
    }
    let album_route = album.and_then(|_| catalog.byline_routes_at(row).map(|routes| routes[1]));
    let mut remaining = width.max(0.0);
    let line = ui.resolve(&style).line_height();
    ui.stack(Node::stack().w_px(remaining).h_px(line), |ui| {
        let runs = credit
            .runs()
            .map(|(text, artist)| (text, artist.map(Route::Artist)))
            .chain(
                album
                    .into_iter()
                    .flat_map(|(separator, album)| [(separator, None), (album, album_route)]),
            );
        let mut x = 0.0;
        for (i, (text, route)) in runs.enumerate() {
            if remaining <= 0.0 {
                break;
            }
            if text.is_empty() {
                continue;
            }
            let natural = ui
                .text_service()
                .width(text, style, None)
                .unwrap_or(0.0)
                .ceil();
            let fit = natural.min(remaining);
            let cell = ui.node(
                Key::Id(i as i64),
                Node::stack()
                    .w_px(fit)
                    .h_px(line)
                    .at(x, 0.0)
                    .flags(Flags::CLIP),
            );
            ui.within(&cell, &mut |ui| {
                if let Some(route) = route {
                    let target = ui.button_content(
                        "credit",
                        &pxui::Button::DEFAULT
                            .variant(variant::ROW)
                            .pad(Edges::ZERO)
                            .look(&BARE)
                            .size(Size::Px(fit), Size::Px(line))
                            .name(text),
                        |ui, state| {
                            let label = style.w_px(fit).role(Role::Unknown);
                            let label = if state.hovered {
                                label.color(INK)
                            } else {
                                label
                            };
                            if underline {
                                let content = ui.node(
                                    "link-label",
                                    Node::column().w_px(fit).h_px(line).look(if state.hovered {
                                        INK_TEXT
                                    } else {
                                        SECONDARY_TEXT
                                    }),
                                );
                                let ink = if state.hovered {
                                    Rgba::token(INK)
                                } else {
                                    Rgba::token(SECONDARY).alpha(97)
                                };
                                let span = pxui::TextSpan::new(0, text.len() as u32).underline(ink);
                                ui.text_line_box(&content, text, label.line_height(line), &[span])
                                    .unwrap();
                            } else {
                                let ink = ui.view_of("ink", &crate::motion::always(), |ui| {
                                    ui.label_at(
                                        "text".into(),
                                        Rect::new(0.0, 0.0, fit, line),
                                        text,
                                        label,
                                    )
                                    .unwrap();
                                    ui.retain_palette_labels();
                                    ui.retain_view_on_resize();
                                });
                                ui.set_node_layout(&ink, &Node::stack().w_px(fit).h_px(line));
                                // The button already gives the credit its accessible name.
                                ui.paint_only_view(&ink);
                            }
                        },
                    );
                    ui.set_role(&target.handle, Role::Link, pxui::A11yStates::ENABLED);
                    if target.clicked {
                        if let Some(tow) = tow
                            && matches!(route, Route::Artist(_))
                        {
                            tow.capture_title(ui, route, &target.handle, ui.resolve(&style).size());
                        }
                        *intent = Some(Intent::Navigate(route));
                    }
                } else if underline {
                    ui.label(text, style.w_px(fit));
                } else {
                    ui.label_at("ink".into(), Rect::new(0.0, 0.0, fit, line), text, style)
                        .unwrap();
                }
            });
            remaining -= fit;
            x += fit;
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flow_matches_swift_baselines_and_trims_wrapped_spaces() {
        let sizes = [
            (81.0, 21.6),
            (5.0, 21.0),
            (12.0, 19.6),
            (5.0, 21.0),
            (206.0, 21.6),
        ];
        let (rects, height) = positions(400.0, sizes);
        assert_eq!(height, 22.0);
        assert_eq!(rects.map(|r| r.y), [0.0, 1.0, 2.0, 1.0, 0.0]);
        assert!((rects[4].x - 103.0).abs() < 0.001);
        let (rects, height) = positions(279.0, sizes);
        assert_eq!(height, 44.0);
        assert_eq!((rects[4].x, rects[4].y), (0.0, 22.0));
        let (rects, height) = positions(
            80.192,
            [
                (80.192, 41.2),
                (3.75, 21.0),
                (14.0, 19.6),
                (3.75, 21.0),
                (80.192, 60.8),
            ],
        );
        assert_eq!(rects[1], Rect::default());
        assert_eq!((rects[2].x, rects[2].y), (0.0, 42.2));
        assert!((height - 123.0).abs() < 0.001, "{height}");
    }

    #[test]
    fn byline_wraps_like_swift_and_routes_links_without_warm_allocations() {
        mem_sys::set_peer(pxui::library_counter);
        let catalog = crate::tests::prepared(vec![lw_core::Song {
            id: Some(1),
            title: "Track".into(),
            artist: "The National".into(),
            album: "High Violet, Trouble Will Find Me".into(),
            album_artist: "Album artist".into(),
            ..Default::default()
        }]);
        let mut player = PlayerView {
            current_id: Some(1),
            artist: "The National",
            album: "High Violet, Trouble Will Find Me",
            ..Default::default()
        };
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let mut frame = pxui::FrameIn::new(400.0, 400.0);
        let mut intent = None;
        crate::testing::frame(&mut ui, &frame, &mut |ui| {
            draw(ui, &player, &catalog, 279.0, &mut intent)
        })
        .unwrap();
        let find = |ui: &Ui, value: &str| {
            *ui.a11y_nodes()
                .iter()
                .find(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == value)
                .unwrap()
        };
        let artist_route = Route::Artist(
            catalog
                .artists
                .iter()
                .position(|artist| artist.title == player.artist)
                .unwrap(),
        );
        let artist = find(&ui, player.artist);
        let album = find(&ui, player.album);
        let dash = ui
            .a11y_nodes()
            .iter()
            .find(|node| ui.a11y_name_of(node) == "—")
            .unwrap();
        assert_eq!((dash.rect.x, dash.rect.y, dash.rect.w), (86.0, 2.0, 12.0));
        assert_eq!(artist.rect.w, 81.0);
        assert_eq!(
            (artist.rect.x, artist.rect.y, album.rect.x, album.rect.y),
            (0.0, 0.0, 0.0, 22.0)
        );
        for cycle in 0..8 {
            mem_sys::local_reset();
            for scale in [1.0, 2.0] {
                frame.wire.scale = scale;
                for width in [100.0, 279.0, 400.0] {
                    for (value, route) in [
                        (player.artist, artist_route),
                        (player.album, Route::Album(0)),
                    ] {
                        let id = find(&ui, value).id;
                        ui.inject_a11y(&[pxui::A11yAction {
                            id,
                            action_code: 1,
                            ..Default::default()
                        }]);
                        frame.wire.time += 0.1;
                        intent = None;
                        crate::testing::frame(&mut ui, &frame, &mut |ui| {
                            draw(ui, &player, &catalog, width, &mut intent)
                        })
                        .unwrap();
                        assert_eq!(intent, Some(Intent::Navigate(route)));
                        let artist = find(&ui, player.artist);
                        let album = find(&ui, player.album);
                        assert_eq!(artist.rect.w, if scale == 1.0 { 81.0 } else { 80.5 });
                        assert!(artist.rect.w <= width && album.rect.w <= width);
                        let (x, y, w, h) = if width == 100.0 {
                            (0.0, 22.0, 78.0, 60.8)
                        } else if width == 279.0 {
                            (0.0, 22.0, 206.0, 21.6)
                        } else {
                            (if scale == 1.0 { 103.0 } else { 102.5 }, 0.0, 206.0, 21.6)
                        };
                        assert!(
                            (album.rect.x - x).abs() < 0.001
                                && (album.rect.y - y).abs() < 0.001
                                && (album.rect.w - w).abs() < 0.001
                                && (album.rect.h - h).abs() < 0.001,
                            "native PlayerBylineFlow at {width}: {:?}",
                            album.rect
                        );
                    }
                }
            }
            if cycle >= 3 {
                assert_eq!(
                    mem_sys::local_alloc_count(),
                    0,
                    "warm measured byline and accessible links"
                );
            }
        }
        for artist in [true, false] {
            let label = if artist {
                "Unadopted artist"
            } else {
                "Unadopted album"
            };
            if artist {
                player.artist = label;
            } else {
                player.album = label;
            }
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                draw(ui, &player, &catalog, 279.0, &mut intent)
            })
            .unwrap();
            let id = find(&ui, label).id;
            ui.inject_a11y(&[pxui::A11yAction {
                id,
                action_code: 1,
                ..Default::default()
            }]);
            intent = None;
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                draw(ui, &player, &catalog, 279.0, &mut intent)
            })
            .unwrap();
            assert_eq!(
                intent, None,
                "metadata awaiting catalog adoption cannot route to an old group"
            );
        }
    }
}

use super::*;
use crate::catalog::Route;
use lw_core::{discovery::Lyrics, models::FileAvailability};

pub(in crate::shell) fn info(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    place: lyrics::Place,
    width: f32,
    intent: &mut Option<Intent>,
) {
    header(ui, player, catalog, place, width, None, intent);
    facts(ui, player, catalog, place, width, intent);
}

pub(in crate::shell) fn header(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    place: lyrics::Place,
    width: f32,
    faces: Option<&std::cell::Cell<super::tabs::Faces>>,
    intent: &mut Option<Intent>,
) {
    let artwork = player.artwork.map_or(0, crate::artwork::Images::revision);
    let library = std::sync::Arc::as_ptr(&catalog.library) as usize;
    let header = ui.view_of(
        "lyrics-header",
        &(player.revision, artwork, library, width.to_bits()),
        |ui| {
            let parts = lyrics::title(ui, player, catalog, place, width, intent);
            if let Some(faces) = faces {
                faces.set(parts);
            }
        },
    );
    ui.set_node_layout(&header, &Node::column().w(Size::Grow).h(Size::Fit));
}

pub(in crate::shell) fn facts(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    place: lyrics::Place,
    width: f32,
    intent: &mut Option<Intent>,
) {
    let artwork = player.artwork.map_or(0, crate::artwork::Images::revision);
    let library = std::sync::Arc::as_ptr(&catalog.library) as usize;
    let Some(index) = player.current_id.and_then(|id| catalog.row_index(id)) else {
        return;
    };
    let row = catalog.row(index);
    let padding = if matches!(place, lyrics::Place::Phone | lyrics::Place::Track) {
        16.0
    } else {
        20.0
    };
    const LINK: pxui::Button = pxui::Button::DEFAULT
        .variant(variant::ROW)
        .size(Size::Grow, Size::Px(19.0))
        .pad(Edges::ZERO)
        .look(&ICON_LOOKS);
    ui.view_of(
        "info-facts",
        &(player.revision, library, artwork, width.to_bits()),
        |ui| {
            // The stock scroller adds a one-point inset even with its frame hidden.
            let layout = Node::column().h(Size::Grow).pad_x(padding - 1.0);
            let scroll = ui.scroll_view("info", layout, |ui| {
                heading(ui, "Credits");
                if let Some(credits) = catalog
                    .discovery
                    .credits
                    .get(index)
                    .filter(|c| !c.artists.is_empty() || !c.remixers.is_empty())
                {
                    for (i, &artist) in credits.artists.iter().chain(&credits.remixers).enumerate()
                    {
                        let Some(group) = catalog.artists.get(artist) else {
                            continue;
                        };
                        if credits
                            .artists
                            .iter()
                            .chain(&credits.remixers)
                            .take(i)
                            .any(|&a| a == artist)
                            || group.title.eq_ignore_ascii_case("Various Artists")
                        {
                            continue;
                        }
                        let role = if credits.remixers.contains(&artist) {
                            "Remix"
                        } else {
                            "Artist"
                        };
                        credit(
                            ui,
                            player,
                            catalog,
                            artist as i64 + 2,
                            group.artwork_row,
                            &group.title,
                            role,
                            Some(Route::Artist(artist)),
                            place,
                            intent,
                        );
                    }
                } else if !row.artist.is_empty() {
                    credit(
                        ui,
                        player,
                        catalog,
                        1,
                        None,
                        row.artist,
                        "Artist",
                        catalog.byline_routes(row.id).map(|routes| routes[0]),
                        place,
                        intent,
                    );
                }
                heading(ui, "About");
                rule(ui, "about-rule", false);
                fact(ui, "Album", |ui| {
                    if ui
                        .button_content("album", &LINK.name(row.album), |ui, state| {
                            if row.album.is_empty() {
                                return;
                            }
                            let label = ui.node(
                                "album-title",
                                Node::stack().w(Size::Grow).h_px(19.0).look(INK_TEXT),
                            );
                            let ink = if state.hovered || state.focused {
                                Rgba::token(INK)
                            } else {
                                Rgba::token(SECONDARY).alpha(97)
                            };
                            let span =
                                pxui::TextSpan::new(0, row.album.len() as u32).underline(ink);
                            ui.text_line_box(
                                &label,
                                row.album,
                                TEXT_13.line_height(19.0).ellipsis(),
                                &[span],
                            )
                            .expect("album title");
                        })
                        .clicked
                        && let Some(routes) = catalog.byline_routes(row.id)
                    {
                        *intent = Some(Intent::Navigate(routes[1]));
                    }
                });
                if let Some(year) = row.release_year {
                    fact(ui, "Year", |ui| {
                        ui.label_digits(format_args!("{year}"), MONO_12.color(INK));
                    });
                }
                if let Some(release) = catalog
                    .discovery
                    .track_to_release
                    .get(index)
                    .and_then(|&album| catalog.discovery.releases.get(album))
                    .filter(|release| !release.genres.is_empty())
                {
                    fact(ui, "Genre", |ui| {
                        ui.label_fmt(
                            format_args!("{}", Genres(&release.genres)),
                            TEXT_13.grow().wrap().color(INK),
                        );
                    });
                }
                if row.track_number.is_some() {
                    fact(ui, "Track", |ui| {
                        ui.label(row.track_label, MONO_12.color(INK));
                    });
                }
                fact(ui, "Length", |ui| {
                    ui.label(row.duration, MONO_12.color(INK));
                });
                let bytes = catalog.library.file_size(index);
                if row.has_format {
                    fact(ui, "Format", |ui| {
                        if let Some(bitrate) = catalog.library.bitrate_kbps(index) {
                            ui.label_fmt(
                                format_args!("{} · {bitrate} kbit/s", row.format),
                                TEXT_13.grow().color(INK),
                            );
                        } else {
                            ui.label(row.format, TEXT_13.grow().color(INK));
                        }
                    });
                }
                if bytes != 0 {
                    fact(ui, "Size", |ui| {
                        ui.label_fmt(
                            format_args!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0)),
                            TEXT_13.color(INK),
                        );
                    });
                }
                fact(ui, "Stored", |ui| {
                    let stored = match (row.pinned, row.availability) {
                        (true, Some(FileAvailability::OnDevice)) => "Kept offline",
                        (_, Some(FileAvailability::OnDevice)) => "On this device",
                        (_, Some(FileAvailability::InCloud)) => "On the server",
                        _ => "Unknown",
                    };
                    ui.row(Node::row().gap(8.0).align(Align::Center), |ui| {
                        compact::list::phone_availability(ui, row, player.downloads.step(row.id));
                        ui.label(stored, TEXT_13.grow().color(INK));
                    });
                });
                if let Some(&plays) = catalog.discovery.play_counts.get(index) {
                    fact(ui, "Plays", |ui| {
                        ui.label_digits(format_args!("{plays}"), MONO_12.color(INK));
                    });
                }
                fact(ui, "Lyrics", |ui| {
                    let status = match catalog
                        .discovery
                        .lyrics
                        .get(&row.id)
                        .map(std::sync::Arc::as_ref)
                    {
                        Some(Lyrics::Synced(_)) => "Synced",
                        Some(Lyrics::Plain(_)) => "Not synced",
                        Some(Lyrics::None) => "None",
                        Some(Lyrics::Error(_)) => "Unavailable",
                        Some(Lyrics::Loading) => "Loading",
                        None => "Unknown",
                    };
                    ui.label(status, TEXT_13.grow().color(INK));
                });
                if let Some(versions) = catalog.discovery.versions.get(index) {
                    let versions = versions.iter().copied().filter(|&other| other != index);
                    let count = versions.clone().count();
                    if count > 0 {
                        heading(ui, "Also on");
                        for other in versions.take(5) {
                            let version = catalog.row(other);
                            let route = catalog.byline_routes(version.id).map(|r| r[1]);
                            let kind = match route {
                                Some(Route::Album(album)) => catalog
                                    .discovery
                                    .releases
                                    .get(album)
                                    .map_or("", |release| release.kind.label()),
                                _ => "",
                            };
                            credit(
                                ui,
                                player,
                                catalog,
                                other as i64 + 2,
                                Some(other),
                                version.album,
                                kind,
                                route,
                                place,
                                intent,
                            );
                        }
                    }
                }
                spacer(ui, "info-bottom", padding);
            });
            ui.style(&scroll, &States::of(Look::NONE), State::default());
        },
    );
}

fn heading(ui: &mut Ui, text: &str) {
    ui.column(Node::column().padding(Edges::ZERO.t(18.0).b(6.0)), |ui| {
        ui.label(text, CAPTION.role(Role::Heading));
    });
}

fn fact(ui: &mut Ui, label: &str, mut body: impl FnMut(&mut Ui)) {
    ui.row(
        Node::row()
            .w(Size::Grow)
            .min_h(31.0)
            .padding(Edges::ZERO.t(6.0).b(6.0))
            .align(Align::Center),
        |ui| {
            ui.label(label, TEXT_13.w_px(76.0).color(SECONDARY));
            ui.column(Node::column().w(Size::Grow), &mut body);
        },
    );
    rule(ui, "fact-divider", false);
}

fn credit(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    key: i64,
    image: Option<usize>,
    text: &str,
    detail: &str,
    route: Option<Route>,
    place: lyrics::Place,
    intent: &mut Option<Intent>,
) {
    let phone = matches!(place, lyrics::Place::Phone | lyrics::Place::Track);
    let height = if phone { 56.0 } else { 48.0 };
    let button = pxui::Button::DEFAULT
        .size(Size::Grow, Size::Px(height))
        .pad(Edges::ZERO)
        .name(text)
        .look(&ICON_LOOKS);
    if ui
        .button_content(key, &button, |ui, _| {
            ui.row(
                Node::row().h_px(height).gap(12.0).align(Align::Center),
                |ui| {
                    let portrait = match route {
                        Some(Route::Artist(index)) => catalog
                            .library
                            .artist_table
                            .as_ref()
                            .and_then(|table| table.rows.get(index)),
                        _ => None,
                    };
                    if let Some(artist) = portrait {
                        super::super::artists::cover(ui, artist, catalog, player, 36.0);
                    } else {
                        compact_player::artwork(ui, catalog, player, image, 36.0);
                    }
                    ui.column(Node::column().w(Size::Grow), |ui| {
                        ui.label(
                            text,
                            if phone { TEXT_15 } else { TEXT_14 }
                                .grow()
                                .ellipsis()
                                .color(INK),
                        );
                        ui.label(
                            detail,
                            if phone { TEXT_13 } else { TEXT_12 }
                                .grow()
                                .color(SECONDARY),
                        );
                    });
                },
            );
        })
        .clicked
        && let Some(route) = route
    {
        *intent = Some(Intent::Navigate(route));
    }
}

// Format catalog genres directly into the label's bounded text buffer.
struct Genres<'a>(&'a [String]);
impl std::fmt::Display for Genres<'_> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, genre) in self.0.iter().enumerate() {
            if index != 0 {
                out.write_str(", ")?;
            }
            out.write_str(genre)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_and_storage_mark_share_the_value_column_in_both_info_panes() {
        let catalog = crate::tests::prepared(
            [(1, "Example album"), (2, "")]
                .map(|(id, album)| lw_core::Song {
                    id: Some(id),
                    title: "Track".into(),
                    album: album.into(),
                    source_availability: Some(FileAvailability::OnDevice),
                    ..Default::default()
                })
                .into(),
        );
        let player = PlayerView {
            current_id: Some(1),
            ..Default::default()
        };
        for (place, inset) in [(lyrics::Place::Phone, 16.0), (lyrics::Place::Panel, 20.0)] {
            let mut ui =
                crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
            ui.set_a11y(true);
            crate::testing::frame(&mut ui, &pxui::FrameIn::new(319.0, 620.0), &mut |ui| {
                facts(ui, &player, &catalog, place, 319.0, &mut None);
            })
            .unwrap();
            let rect = |role, name| {
                ui.a11y_nodes()
                    .iter()
                    .find(|node| node.is_role(role) && ui.a11y_name_of(node) == name)
                    .expect(name)
                    .rect
            };
            let album = rect(Role::Button, "Example album");
            let mark = rect(Role::Image, "On this device");
            let stored = rect(Role::Label, "On this device");
            assert_eq!(album.x, inset + 76.0);
            assert_eq!((mark.x, mark.w, mark.h), (album.x, 8.0, 8.0));
            assert_eq!(stored.x, mark.x + 16.0);
            let untagged = PlayerView {
                current_id: Some(2),
                revision: 1,
                ..player
            };
            crate::testing::frame(&mut ui, &pxui::FrameIn::new(319.0, 620.0), &mut |ui| {
                facts(ui, &untagged, &catalog, place, 319.0, &mut None);
            })
            .unwrap();
        }
    }
}

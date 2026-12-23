use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::PathBuf;

use iced::animation::Easing;
use iced::keyboard::Key;
use iced::keyboard::key::Named;
use iced::time::{Duration, Instant};
use iced::widget::text_editor::{Binding, KeyPress};
use iced::widget::{
    Space, button, center, column, container, mouse_area, pane_grid, row, rule, scrollable, stack,
    text, text_editor,
};
use iced::{
    Alignment, Animation, Background, Color, Element, Event, Font, Length, Padding, Settings,
    Shadow, Subscription, Theme, Vector, border, color, event, mouse, window,
};
use rusqlite::Connection;
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;

const RAIL_WIDTH: f32 = 48.0;
const MIN_WIDTH: f32 = 180.0;
const MAX_WIDTH: f32 = 480.0;
const HANDLE_WIDTH: f32 = 6.0;
const TOP_BAR_HEIGHT: f32 = 40.0;
const SPACE: &str = "default";
const ICONS: Font = Font::with_name("lucide");
const HOUSE: char = '\u{e0f5}';
const TERMINAL: char = '\u{e181}';
const TABLE: char = '\u{e17d}';
const CHEVRON_RIGHT: char = '\u{e06f}';
const CHEVRON_DOWN: char = '\u{e06d}';
const ZAP: char = '\u{e1b4}';
const ERASER: char = '\u{e28f}';
const REFRESH: char = '\u{e145}';
const LABEL_SIZE: f32 = 12.0;
// Catppuccin Mocha blue.
const BLUE: Color = color!(0x89b4fa);
// A space's user_version is how many of these have run. Append only: never edit or reorder
// an entry, since existing spaces have already applied it.
const MIGRATIONS: &[&str] = &["
    create table todos (
        id integer primary key,
        title text not null,
        -- Local wall-clock time: 'YYYY-MM-DD', or 'YYYY-MM-DD HH:MM' when there's a time.
        due text,
        done integer not null default 0 check (done in (0, 1)),
        note text,
        created text not null default (datetime('now', 'localtime'))
    ) strict;
"];

struct Flight {
    sidebar: Animation<bool>,
    width: f32,
    resizing: bool,
    now: Instant,
    page: Page,
    panes: pane_grid::State<Section>,
    db: Connection,
    editor: text_editor::Content,
    output: Option<rusqlite::Result<Output>>,
    schema: rusqlite::Result<Vec<Table>>,
    expanded: HashSet<String>,
}

struct Table {
    name: String,
    columns: Vec<Field>,
}

struct Field {
    name: String,
    kind: String,
    primary: bool,
    required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Page {
    Hello,
    Console,
}

enum Section {
    Query,
    Output,
    Schema,
}

enum Output {
    Rows {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Changed(usize),
}

#[derive(Debug, Clone)]
enum Message {
    ToggleSidebar,
    Frame(Instant),
    StartResize,
    Resize(f32),
    EndResize,
    Open(Page),
    Edit(text_editor::Action),
    Run,
    ToggleTable(String),
    ResizePane(pane_grid::ResizeEvent),
    ClearOutput,
    RefreshSchema,
}

fn main() -> iced::Result {
    iced::application(boot, update, view)
        .title("flight")
        .settings(Settings {
            default_text_size: 14.into(),
            ..Settings::default()
        })
        .font(include_bytes!("../fonts/lucide.ttf"))
        .subscription(subscription)
        .window(window::Settings {
            platform_specific: window::settings::PlatformSpecific {
                application_id: "flight".to_string(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run()
}

fn boot() -> Flight {
    // boot can't return a Result, so a space that can't be opened ends flight here.
    let dir = data_dir().join(SPACE);
    fs::create_dir_all(&dir).expect("create space directory");
    let mut db = Connection::open(dir.join("flight.db")).expect("open space database");
    // Keeps each space confined to its own database: ATTACH can't open another space's file.
    db.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)
        .expect("disable ATTACH");
    migrate(&mut db).expect("migrate space database");
    let schema = schema(&db);
    Flight {
        sidebar: Animation::new(false)
            .duration(Duration::from_millis(200))
            .easing(Easing::EaseOut),
        width: 240.0,
        resizing: false,
        now: Instant::now(),
        page: Page::Hello,
        panes: pane_grid::State::with_configuration(pane_grid::Configuration::Split {
            axis: pane_grid::Axis::Vertical,
            ratio: 0.75,
            a: Box::new(pane_grid::Configuration::Split {
                axis: pane_grid::Axis::Horizontal,
                ratio: 0.5,
                a: Box::new(pane_grid::Configuration::Pane(Section::Query)),
                b: Box::new(pane_grid::Configuration::Pane(Section::Output)),
            }),
            b: Box::new(pane_grid::Configuration::Pane(Section::Schema)),
        }),
        db,
        editor: text_editor::Content::new(),
        output: None,
        schema,
        expanded: HashSet::new(),
    }
}

// XDG base directory spec: $XDG_DATA_HOME, or ~/.local/share when it's unset.
fn data_dir() -> PathBuf {
    let base = match env::var_os("XDG_DATA_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(env::var_os("HOME").expect("HOME is set")).join(".local/share"),
    };
    base.join("flight")
}

fn migrate(db: &mut Connection) -> rusqlite::Result<()> {
    let tx = db.transaction()?;
    let version = tx.pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0))? as usize;
    assert!(
        version <= MIGRATIONS.len(),
        "space is at schema version {version}, newer than this flight knows ({})",
        MIGRATIONS.len()
    );
    // Rewriting the same user_version is still a write: it would touch the file on every launch.
    if version == MIGRATIONS.len() {
        return Ok(());
    }
    for sql in &MIGRATIONS[version..] {
        tx.execute_batch(sql)?;
    }
    tx.pragma_update(None, "user_version", MIGRATIONS.len() as u32)?;
    tx.commit()
}

fn run(db: &Connection, sql: &str) -> rusqlite::Result<Output> {
    let mut statement = db.prepare(sql)?;
    if statement.column_count() == 0 {
        return Ok(Output::Changed(statement.execute([])?));
    }
    let columns: Vec<String> = statement.column_names().map(String::from).collect();
    let count = columns.len();
    let rows = statement
        .query_map([], |row| {
            (0..count)
                .map(|i| row.get_ref(i).map(format_value))
                .collect()
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Output::Rows { columns, rows })
}

fn schema(db: &Connection) -> rusqlite::Result<Vec<Table>> {
    let mut tables = db.prepare(
        "select name from sqlite_schema
         where type in ('table', 'view') and name not like 'sqlite_%'
         order by name",
    )?;
    let mut fields =
        db.prepare("select name, type, pk, \"notnull\" from pragma_table_info(?1) order by cid")?;
    let names = tables
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    names
        .into_iter()
        .map(|name| {
            let columns = fields
                .query_map([&name], |row| {
                    Ok(Field {
                        name: row.get(0)?,
                        kind: row.get(1)?,
                        primary: row.get::<_, i64>(2)? > 0,
                        required: row.get(3)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
            Ok(Table { name, columns })
        })
        .collect()
}

fn format_value(value: ValueRef) -> String {
    match value {
        ValueRef::Null => "NULL".to_string(),
        ValueRef::Integer(n) => n.to_string(),
        ValueRef::Real(n) => n.to_string(),
        ValueRef::Text(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        ValueRef::Blob(bytes) => format!("<{} bytes>", bytes.len()),
    }
}

fn update(flight: &mut Flight, message: Message) {
    match message {
        Message::ToggleSidebar => {
            flight.now = Instant::now();
            let open = flight.sidebar.value();
            flight.sidebar.go_mut(!open, flight.now);
        }
        Message::Frame(now) => flight.now = now,
        Message::StartResize => flight.resizing = true,
        Message::Resize(x) => flight.width = x.clamp(MIN_WIDTH, MAX_WIDTH),
        Message::EndResize => flight.resizing = false,
        Message::Open(page) => flight.page = page,
        Message::Edit(action) => flight.editor.perform(action),
        Message::Run => {
            flight.output = Some(run(&flight.db, &flight.editor.text()));
            flight.schema = schema(&flight.db);
        }
        Message::ToggleTable(name) => {
            if !flight.expanded.remove(&name) {
                flight.expanded.insert(name);
            }
        }
        Message::ResizePane(event) => flight.panes.resize(event.split, event.ratio),
        Message::ClearOutput => flight.output = None,
        Message::RefreshSchema => flight.schema = schema(&flight.db),
    }
}

// Frames and cursor events are only requested while needed, so flight stays idle otherwise.
fn subscription(flight: &Flight) -> Subscription<Message> {
    let frames = if flight.sidebar.is_animating(flight.now) {
        window::frames().map(Message::Frame)
    } else {
        Subscription::none()
    };
    let drag = if flight.resizing {
        event::listen_with(|event, _, _| match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                Some(Message::Resize(position.x))
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                Some(Message::EndResize)
            }
            _ => None,
        })
    } else {
        Subscription::none()
    };
    Subscription::batch([frames, drag])
}

fn view(flight: &Flight) -> Element<'_, Message> {
    let animating = flight.sidebar.is_animating(flight.now);
    let open = flight.sidebar.value();
    let progress = flight.sidebar.interpolate(0.0, 1.0, flight.now);
    let width = RAIL_WIDTH + (flight.width - RAIL_WIDTH) * progress;

    let chevron = if progress > 0.5 { "‹" } else { "›" };
    let toggle = button(center(text(chevron).size(20)))
        .width(32)
        .height(32)
        .padding(0)
        .style(button::text)
        .on_press(Message::ToggleSidebar);

    let content = column![
        entry(flight, Page::Hello, HOUSE, "Hello"),
        entry(flight, Page::Console, TERMINAL, "Console"),
        Space::new().height(Length::Fill),
        toggle
    ]
    .width(Length::Fill)
    .padding(8)
    .spacing(4)
    .align_x(Alignment::End);

    let mut sidebar = stack![content].width(width).height(Length::Fill);
    if open && !animating {
        let handle = mouse_area(Space::new().width(HANDLE_WIDTH).height(Length::Fill))
            .on_press(Message::StartResize)
            .interaction(mouse::Interaction::ResizingHorizontally);
        sidebar = sidebar.push(
            container(handle)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::End),
        );
    }

    let page = match flight.page {
        Page::Hello => center(text("Hello, world!").size(32)).into(),
        Page::Console => console(flight),
    };

    let main = container(page)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|theme: &Theme| container::Style {
            background: Some(theme.extended_palette().background.base.color.into()),
            border: border::rounded(border::radius(12).bottom_right(0)),
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.25),
                offset: Vector::ZERO,
                blur_radius: 12.0,
            },
            ..container::Style::default()
        });

    let root = container(column![
        Space::new().height(TOP_BAR_HEIGHT),
        row![sidebar, main]
    ])
    .style(|theme: &Theme| container::Style {
        background: Some(theme.extended_palette().background.weak.color.into()),
        ..container::Style::default()
    });

    // Keeps the resize cursor while dragging, even once the pointer leaves the handle.
    let mut area = mouse_area(root);
    if flight.resizing {
        area = area.interaction(mouse::Interaction::ResizingHorizontally);
    }
    area.into()
}

fn entry<'a>(flight: &Flight, page: Page, icon: char, label: &'a str) -> Element<'a, Message> {
    let active = flight.page == page;
    // Clipped and unwrapped so the label slides under the rail as the sidebar collapses.
    let content = container(
        row![
            text(icon).font(ICONS).size(16),
            text(label).wrapping(text::Wrapping::None)
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .clip(true);
    button(content)
        .width(Length::Fill)
        .padding([6, 8])
        .style(move |theme: &Theme, status| {
            let mut style = button::text(theme, status);
            if active {
                style.background = Some(theme.extended_palette().background.strong.color.into());
            }
            style.border = border::rounded(6);
            style
        })
        .on_press(Message::Open(page))
        .into()
}

fn console(flight: &Flight) -> Element<'_, Message> {
    let panes = pane_grid(&flight.panes, |_, section, _| {
        pane_grid::Content::new(match section {
            Section::Query => query(flight),
            Section::Output => output(flight),
            Section::Schema => schema_pane(flight),
        })
    })
    .min_size(120)
    .on_resize(6, Message::ResizePane)
    .style(|theme: &Theme| {
        let hidden = pane_grid::Line {
            color: Color::TRANSPARENT,
            width: 0.0,
        };
        pane_grid::Style {
            hovered_split: hidden,
            picked_split: hidden,
            ..pane_grid::default(theme)
        }
    });
    container(panes).padding([8, 0]).into()
}

fn query(flight: &Flight) -> Element<'_, Message> {
    let editor = text_editor(&flight.editor)
        .font(Font::MONOSPACE)
        .height(Length::Fill)
        .padding([4, 16])
        .on_action(Message::Edit)
        .key_binding(|press: KeyPress| {
            let focused = matches!(press.status, text_editor::Status::Focused { .. });
            if focused && press.key == Key::Named(Named::Enter) && press.modifiers.command() {
                return Some(Binding::Custom(Message::Run));
            }
            Binding::from_key_press(press)
        })
        .style(|theme: &Theme, _| {
            let palette = theme.extended_palette();
            text_editor::Style {
                background: Background::Color(Color::TRANSPARENT),
                border: border::rounded(0),
                placeholder: palette.secondary.base.color,
                value: palette.background.base.text,
                selection: Color { a: 0.3, ..BLUE },
            }
        });

    column![header("Query", ZAP, Message::Run), editor].into()
}

fn output(flight: &Flight) -> Element<'_, Message> {
    let output: Element<'_, Message> = match &flight.output {
        None => Space::new().into(),
        Some(Ok(Output::Rows { columns, rows })) => row((0..columns.len()).map(|i| {
            let header = text(&columns[i])
                .font(Font::MONOSPACE)
                .style(text::secondary);
            let cells = rows
                .iter()
                .map(|cells| text(&cells[i]).font(Font::MONOSPACE).into());
            column![header].extend(cells).spacing(4).into()
        }))
        .spacing(24)
        .into(),
        Some(Ok(Output::Changed(count))) => text!("{count} rows changed")
            .font(Font::MONOSPACE)
            .style(text::secondary)
            .into(),
        Some(Err(error)) => text(error.to_string())
            .font(Font::MONOSPACE)
            .style(text::danger)
            .into(),
    };

    let output = scrollable(container(output).padding([4, 16]))
        .direction(scrollable::Direction::Both {
            vertical: scrollable::Scrollbar::default(),
            horizontal: scrollable::Scrollbar::default(),
        })
        .width(Length::Fill)
        .height(Length::Fill);

    // The rule sits on the split, so it doubles as the drag handle's visible edge.
    column![
        rule::horizontal(1).style(rule::weak),
        header("Output", ERASER, Message::ClearOutput),
        output
    ]
    .into()
}

fn schema_pane(flight: &Flight) -> Element<'_, Message> {
    let tables: Element<'_, Message> = match &flight.schema {
        Ok(tables) => column(tables.iter().map(|table| schema_table(flight, table)))
            .spacing(2)
            .padding([0, 8])
            .into(),
        Err(error) => container(text(error.to_string()).style(text::danger))
            .padding([0, 16])
            .into(),
    };

    row![
        rule::vertical(1).style(rule::weak),
        column![
            header("Schema", REFRESH, Message::RefreshSchema),
            scrollable(tables).height(Length::Fill)
        ]
    ]
    .into()
}

fn subtle(theme: &Theme, status: button::Status) -> button::Style {
    let mut style = button::text(theme, status);
    if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        style.background = Some(theme.extended_palette().background.weak.color.into());
    }
    style.border = border::rounded(6);
    style
}

fn header(name: &str, icon: char, message: Message) -> Element<'_, Message> {
    let action = button(text(icon).font(ICONS))
        .padding(6)
        .style(subtle)
        .on_press(message);
    row![
        container(text(name).size(LABEL_SIZE).style(text::secondary)).padding([8, 16]),
        Space::new().width(Length::Fill),
        action
    ]
    .align_y(Alignment::Center)
    .padding(Padding::ZERO.right(8))
    .into()
}

fn schema_table<'a>(flight: &Flight, table: &'a Table) -> Element<'a, Message> {
    let expanded = flight.expanded.contains(&table.name);
    let chevron = if expanded {
        CHEVRON_DOWN
    } else {
        CHEVRON_RIGHT
    };
    let header = button(
        row![
            text(chevron)
                .font(ICONS)
                .size(LABEL_SIZE)
                .style(text::secondary),
            text(TABLE).font(ICONS),
            text(&table.name).wrapping(text::Wrapping::None)
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([4, 8])
    .style(subtle)
    .on_press(Message::ToggleTable(table.name.clone()));

    if !expanded {
        return header.into();
    }
    let fields = table.columns.iter().map(|field| {
        let mut flags = field.kind.clone();
        if field.primary {
            flags.push_str(" pk");
        }
        if field.required {
            flags.push_str(" not null");
        }
        row![
            text(&field.name).wrapping(text::Wrapping::None),
            text(flags)
                .size(LABEL_SIZE)
                .style(text::secondary)
                .wrapping(text::Wrapping::None)
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    });
    column![
        header,
        column(fields)
            .spacing(4)
            .padding(Padding::from([4, 0]).left(48))
    ]
    .into()
}

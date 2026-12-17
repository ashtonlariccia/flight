use iced::animation::Easing;
use iced::time::{Duration, Instant};
use iced::widget::{Space, button, center, column, container, mouse_area, row, stack, text};
use iced::{
    Alignment, Animation, Color, Element, Event, Length, Shadow, Subscription, Theme, Vector,
    border, event, mouse, window,
};

const RAIL_WIDTH: f32 = 48.0;
const MIN_WIDTH: f32 = 180.0;
const MAX_WIDTH: f32 = 480.0;
const HANDLE_WIDTH: f32 = 6.0;
const TOP_BAR_HEIGHT: f32 = 40.0;

struct Flight {
    sidebar: Animation<bool>,
    width: f32,
    resizing: bool,
    now: Instant,
}

#[derive(Debug, Clone)]
enum Message {
    ToggleSidebar,
    Frame(Instant),
    StartResize,
    Resize(f32),
    EndResize,
}

fn main() -> iced::Result {
    iced::application(boot, update, view)
        .title("flight")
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
    Flight {
        sidebar: Animation::new(false)
            .duration(Duration::from_millis(200))
            .easing(Easing::EaseOut),
        width: 240.0,
        resizing: false,
        now: Instant::now(),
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

    let content = column![Space::new().height(Length::Fill), toggle]
        .width(Length::Fill)
        .padding(8)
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

    let main = container(center(text("Hello, world!").size(32)))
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

use iced::widget::{center, text};
use iced::{Element, window};

fn main() -> iced::Result {
    iced::application(|| (), |_: &mut (), _: ()| {}, view)
        .title("flight")
        .window(window::Settings {
            platform_specific: window::settings::PlatformSpecific {
                application_id: "flight".to_string(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run()
}

fn view(_: &()) -> Element<'_, ()> {
    center(text("Hello, world!").size(32)).into()
}

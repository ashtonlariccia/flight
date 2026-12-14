use iced::Element;
use iced::widget::{center, text};

fn main() -> iced::Result {
    iced::application(|| (), |_: &mut (), _: ()| {}, view)
        .title("flight")
        .run()
}

fn view(_: &()) -> Element<'_, ()> {
    center(text("Hello, world!").size(32)).into()
}

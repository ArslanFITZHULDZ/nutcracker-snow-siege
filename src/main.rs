use macroquad::prelude::*;

fn conf() -> Conf {
    Conf {
        window_title: "Nutcracker: Snow Siege".to_owned(),
        window_width: 1280,
        window_height: 720,
        high_dpi: true,
        sample_count: 1,
        window_resizable: true,
        ..Default::default()
    }
}

#[macroquad::main(conf)]
async fn main() {
    snow_siege::game::run().await;
}

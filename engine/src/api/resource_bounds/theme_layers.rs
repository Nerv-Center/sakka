//! An editor preview in a space's theme bundles that theme's stylesheet again
//! while it holds the project's read lock. The bundling time must grow with
//! the stylesheet, not with the square of the layer names it declares.

use super::support::{Instance, default_theme_source, send};
use std::time::{Duration, Instant};

const THEME: &str = "rb-layers";
/// Two sizes of layer list, three times apart. Time in proportion to the list
/// grows threefold between them; time in proportion to its square, ninefold.
const NAMES: [usize; 2] = [20_000, 60_000];
/// Growth between the two sizes past which the bundling is not linear.
const MOST_GROWTH: f64 = 5.0;

/// The default theme's stylesheet followed by one `@layer` statement naming
/// `names` layers.
fn layered_sheet(base: &str, names: usize) -> String {
    let list = (0..names)
        .map(|index| format!("l{index}"))
        .collect::<Vec<_>>()
        .join(",");
    format!("{base}\n@layer {list};\n")
}

/// The time an author's preview in [`THEME`] takes once the operator's
/// stylesheet for it declares `names` layers.
async fn preview_with_layers(instance: &Instance, base: &str, names: usize) -> Duration {
    instance
        .save_theme_file(THEME, "static/style.css", &layered_sheet(base, names))
        .await;
    let started = Instant::now();
    let previewed = send(&instance.app, instance.theme_preview(THEME)).await;
    let took = started.elapsed();
    eprintln!(
        "{names} layer names: preview answered {} after {took:?}, {}",
        previewed.status, previewed.start
    );
    assert!(previewed.status.is_success(), "preview: {previewed:?}");
    took
}

/// The faster of two previews with `names` layers, so that other work on the
/// machine during one of them does not count as bundling time.
async fn fastest_preview(instance: &Instance, base: &str, names: usize) -> Duration {
    let first = preview_with_layers(instance, base, names).await;
    let second = preview_with_layers(instance, base, names).await;
    first.min(second)
}

#[tokio::test]
async fn a_theme_preview_takes_time_in_proportion_to_its_layer_list() {
    let instance = Instance::build().await;
    instance.install_default_theme();
    instance.install_space_theme(THEME).await;
    let base = std::fs::read_to_string(default_theme_source().join("static/style.css"))
        .expect("default theme stylesheet");
    let smaller = fastest_preview(&instance, &base, NAMES[0]).await;
    let larger = fastest_preview(&instance, &base, NAMES[1]).await;
    let growth = larger.as_secs_f64() / smaller.as_secs_f64();
    assert!(
        growth < MOST_GROWTH,
        "three times the layer names took {growth:.1} times as long \
         ({smaller:?}, then {larger:?})"
    );
}

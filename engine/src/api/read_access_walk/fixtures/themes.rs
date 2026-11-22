//! Theme, component, library and instance configuration routes.

use super::item;
use crate::api::read_access_walk::markers::{Actor, Kind, Marker, Space};
use crate::api::read_access_walk::walk::Case;
use crate::api::read_access_walk::world::LIB_MODULE;

fn answers(uri: &str) -> Vec<Case> {
    vec![Case::answers(
        uri,
        Actor::Owner,
        "returns instance data with no seeded marker",
    )]
}

/// One case per assigned theme, compared against a never-existing theme name.
fn per_theme(path: impl Fn(&str) -> String) -> Vec<Case> {
    Space::ALL
        .into_iter()
        .map(|space| {
            let theme = item(Kind::Theme, space);
            Case::answers(
                path(&theme.name()),
                Actor::Owner,
                "reads the theme the URI names",
            )
            .absent(theme, theme.name())
        })
        .collect()
}

fixtures! {
    theme_tokens: "/themes/{name}/tokens" => |_| per_theme(|t| format!("/themes/{t}/tokens"));
    theme_structure: "/themes/{name}/structure" => |_| per_theme(|t| format!("/themes/{t}/structure"));
    theme_background: "/themes/{name}/background" => |_| per_theme(|t| format!("/themes/{t}/background"));
    theme_decoration: "/themes/{name}/decoration" => |_| per_theme(|t| format!("/themes/{t}/decoration"));
    theme_overrides: "/themes/{name}/overrides" => |_| per_theme(|t| format!("/themes/{t}/overrides"));
    theme_export: "/themes/{name}/export" => |_| per_theme(|t| format!("/themes/{t}/export"));
    theme_files: "/themes/{name}/files" => |_| per_theme(|t| format!("/themes/{t}/files"));
    theme_file: "/themes/{name}/files/{*path}" => |_| per_theme(|t| format!("/themes/{t}/files/theme.toml"));
    theme_fonts: "/themes/{name}/fonts" => |_| per_theme(|t| format!("/themes/{t}/fonts"));
    theme_manifest: "/themes/{name}/manifest" => |_| per_theme(|t| format!("/themes/{t}/manifest"));
    theme_card_styles: "/themes/{name}/card-styles" => |_| per_theme(|t| format!("/themes/{t}/card-styles"));
    theme_card_preview: "/themes/{name}/card-styles/{style}/preview" => |_| per_theme(|t| format!("/themes/{t}/card-styles/minimal/preview"));
    theme_section_styles: "/themes/{name}/section-styles" => |_| per_theme(|t| format!("/themes/{t}/section-styles"));
    theme_section_preview: "/themes/{name}/section-styles/{style}/preview" => |_| per_theme(|t| format!("/themes/{t}/section-styles/list/preview"));
    theme_hero_styles: "/themes/{name}/hero-styles" => |_| per_theme(|t| format!("/themes/{t}/hero-styles"));
    theme_hero_decorators: "/themes/{name}/hero-decorators" => |_| per_theme(|t| format!("/themes/{t}/hero-decorators"));
    theme_hero_preview: "/themes/{name}/hero-styles/{style}/preview" => |_| per_theme(|t| format!("/themes/{t}/hero-styles/focus/preview"));
    theme_decorator_preview: "/themes/{name}/hero-decorators/{key}/preview" => |_| per_theme(|t| format!("/themes/{t}/hero-decorators/rune/preview"));
    theme_home_preview: "/themes/{name}/home-spaces-preview" => |_| per_theme(|t| format!("/themes/{t}/home-spaces-preview"));
    theme_card: "/themes/{name}/cards/{key}" => |_| per_theme(|t| format!("/themes/{t}/cards/minimal"));
    theme_section: "/themes/{name}/sections/{key}" => |_| per_theme(|t| format!("/themes/{t}/sections/list"));
    themes: "/themes" => |_| vec![
        Case::shows("/themes", Actor::Owner, item(Kind::Theme, Space::Private)),
    ];
    theme_assignments: "/theme-assignments" => |_| vec![
        Case::shows("/theme-assignments", Actor::Owner, item(Kind::Theme, Space::Private)),
    ];
    theme_config: "/theme-configs/{scope}/{key}" => |_| Space::ALL
        .into_iter()
        .map(|space| {
            let theme = item(Kind::Theme, space);
            Case::answers(
                format!("/theme-configs/space/{}?theme={}", space.slug(), theme.name()),
                Actor::Owner,
                "reads a theme configuration blob",
            )
            .absent(item(Kind::Space, space), space.slug())
        })
        .collect();
    theme_tokens_css: "/theme-tokens.css" => |_| per_theme(|t| format!("/theme-tokens.css?theme={t}"));
    addons_css: "/addons.css" => |_| answers("/addons.css");
    addon_slots: "/addon-slots" => |_| answers("/addon-slots");
    addons: "/addons" => |_| answers("/addons");
    addon_placements: "/addon-placements" => |_| answers("/addon-placements");
    lib_list: "/lib" => |_| answers("/lib");
    lib_module: "/lib/{name}" => |_| vec![
        Case::shows(format!("/lib/{LIB_MODULE}"), Actor::Owner, Marker::InstanceAdmin),
    ];
    bundles: "/bundles" => |_| answers("/bundles");
    snippets: "/snippets" => |_| answers("/snippets");
    components: "/components" => |_| answers("/components");
    component_config: "/components/{name}/config" => |world| answers(&format!("/components/{}/config", world.component));
    component_fixture: "/components/{name}/fixture" => |world| answers(&format!("/components/{}/fixture", world.component));
    home_sections: "/home-sections" => |_| answers("/home-sections");
    portal_config: "/portal/config" => |_| answers("/portal/config");
    packages: "/packages" => |_| answers("/packages");
    media_backends: "/media/backends" => |_| answers("/media/backends");
    media_config: "/media/config" => |_| answers("/media/config");
    git_config: "/git/config" => |_| answers("/git/config");
    git_status: "/git/status" => |_| answers("/git/status");
    layout: "/layout" => |_| answers("/layout");
    lsp_status: "/lsp/status" => |_| answers("/lsp/status");
    instance_settings: "/settings/instance" => |_| answers("/settings/instance");
}

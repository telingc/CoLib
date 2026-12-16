const MCP_PANEL_HTML: &str = include_str!("../../web/dist/panel.html");
const GITHUB_PAGES_TEMPLATE: &str = include_str!("../../web/dist/pages.html");

/// Self-contained shadcn/ui MCP App panel, served at a versioned resource URI.
pub fn render_mcp_panel_html() -> &'static str {
    MCP_PANEL_HTML
}

/// Raw sanitized shadcn/ui static site template for GitHub Pages CI injection.
pub fn render_github_pages_template() -> &'static str {
    GITHUB_PAGES_TEMPLATE
}

/// Self-contained sanitized shadcn/ui static site for GitHub Pages (`colib build-pages`).
pub fn render_github_pages_html(dashboard_json: &str) -> String {
    let safe_json = dashboard_json.replace("</", "<\\/");
    GITHUB_PAGES_TEMPLATE.replace(
        "<script id=\"colib-data\" type=\"application/json\">{}</script>",
        &format!("<script id=\"colib-data\" type=\"application/json\">{safe_json}</script>"),
    )
}

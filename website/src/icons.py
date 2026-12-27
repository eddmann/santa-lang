"""Inline interface glyphs."""

from markupsafe import Markup

PATHS = {
    "format": "M4 5h16M8 10h12M8 15h9M4 20h12M3 10l2 2.5L3 15",
    "arrow": "M4 12h16m-7-7 7 7-7 7",
    "terminal": "m4 5 7 7-7 7m9 0h7",
    "copy": "M14 7V4a1 1 0 0 0-1-1H4a1 1 0 0 0-1 1v9a1 1 0 0 0 1 1h3M9 9h12v12H9z",
    "search": "M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 0 1 15 0ZM16 16l5 5",
    "external": "M6 18 18 6M7 6h11v11",
    "down": "m5 9 7 7 7-7",
    "moon": "M21 13a9 9 0 0 1-10-10 9 9 0 1 0 10 10Z",
    "sun": "M17 12a5 5 0 1 1-10 0 5 5 0 1 1 10 0ZM12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1",
    "menu": "M3 6h18M3 12h18M3 18h18",
    "close": "M5 5l14 14M19 5 5 19",
    "link": "M9 15l6-6m-3-3 2-2a4 4 0 0 1 6 6l-2 2m-6 6-2 2a4 4 0 0 1-6-6l2-2",
    "play": "M6 4 20 12 6 20Z",
    "check": "m4 12 6 6 10-12",
    "github": "M12 .6a11.7 11.7 0 0 0-3.7 22.8c.6.1.8-.3.8-.6v-2.3c-3.2.7-3.9-1.4-3.9-1.4-.5-1.4-1.3-1.7-1.3-1.7-1.1-.7.1-.7.1-.7 1.2.1 1.8 1.2 1.8 1.2 1.1 1.8 2.8 1.3 3.4 1 .1-.8.4-1.3.7-1.6-2.6-.3-5.3-1.3-5.3-5.8 0-1.3.5-2.4 1.2-3.2-.1-.3-.5-1.5.1-3.1 0 0 1-.3 3.3 1.2a12 12 0 0 1 5.9 0C17.4 4.9 18.4 5.2 18.4 5.2c.6 1.6.2 2.8.1 3.1.8.8 1.2 1.9 1.2 3.2 0 4.5-2.7 5.5-5.3 5.8.4.4.8 1.1.8 2.2v3.3c0 .3.2.7.8.6A11.7 11.7 0 0 0 12 .6Z",
}


def icon(name):
    filled = name in ("play", "github")
    return Markup(
        f'<svg aria-hidden="true" class="i-{name}" width="20" height="20" viewBox="0 0 24 24" fill="{"currentColor" if filled else "none"}" stroke="currentColor" stroke-width="{0 if name == "github" else 2}" stroke-linecap="round" stroke-linejoin="round"><path d="{PATHS[name]}"/></svg>'
    )

"""Refresh the checked-in social card after building the site."""

import base64
import os
from pathlib import Path

from playwright.sync_api import sync_playwright

HERE = Path(__file__).resolve().parent


def asset(name, kind):
    data = (HERE / "dist" / name).read_bytes()
    return f"data:{kind};base64," + base64.b64encode(data).decode()


def main():
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(executable_path=os.getenv("CHROMIUM"))
        page = browser.new_page(viewport={"width": 1200, "height": 630})
        page.set_content(f"""<!doctype html><style>
        @font-face {{ font-family:Space; src:url({asset("fonts/space-grotesk.woff2","font/woff2")}); }}
        body {{ margin:0; height:630px; color:#152337; font:700 116px/1 Space;
                letter-spacing:-7px; background:linear-gradient(#deefff,#f8fcff); }}
        main {{ display:flex; align-items:center; justify-content:center; gap:38px; padding-top:118px; }}
        img {{ image-rendering:pixelated; }}
        p {{ text-align:center; margin:35px 0; font-size:56px; letter-spacing:-3px; }}
        span {{ color:#db3036; }}
        footer {{ position:absolute; bottom:0; line-height:0; }}
        </style>
        <main><img width="192" src="{asset("hat.svg","image/svg+xml")}">santa-lang 2.0</main>
        <p>Do a lot with <span>a little.</span></p>
        <footer><img width="1200" src="{asset("winter.png","image/png")}"></footer>""")
        page.evaluate("document.fonts.ready")
        page.screenshot(path=HERE / "public/social.png")
        browser.close()


if __name__ == "__main__":
    main()

"""Render the share card from the same winter scene as the home page."""

import functools
import os
import threading
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from playwright.sync_api import sync_playwright

HERE = Path(__file__).resolve().parent


def main():
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(executable_path=os.getenv("CHROMIUM"))
        page = browser.new_page(viewport={"width": 1200, "height": 630}, reduced_motion="reduce")
        handler = functools.partial(SimpleHTTPRequestHandler, directory=str(HERE / "dist"))
        with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
            threading.Thread(target=server.serve_forever, daemon=True).start()
            try:
                page.goto(f"http://127.0.0.1:{server.server_port}/")
                page.evaluate("document.fonts.ready")
            finally:
                server.shutdown()
        page.add_style_tag(content="""
            .top nav, .top .actions, .snowfield .buttons, #motion,
            .winter-hub, footer {display:none}
            .snowfield .wrap {height:551px; padding-top:84px}
            .brand {font-size:34px}
            .snowfield h1 {font-size:92px}
            .snowfield p {font-size:22px}
        """)
        page.evaluate("new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))")
        page.screenshot(path=HERE / "public/social.png")
        browser.close()


if __name__ == "__main__":
    main()

"""Gera os prints de divulgação a partir da demo (dados fictícios).

PowerShell, na raiz: npm run demo:build; python demo/prints.py <pasta de saída>
Requer o Playwright para Python e o Google Chrome.
"""

import functools
import http.server
import pathlib
import sys
import threading

from playwright.sync_api import sync_playwright

out = pathlib.Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
dist = pathlib.Path(__file__).parent / "dist"


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


server = http.server.ThreadingHTTPServer(
    ("127.0.0.1", 0), functools.partial(Quiet, directory=str(dist))
)
threading.Thread(target=server.serve_forever, daemon=True).start()

with sync_playwright() as p:
    # Sem WebGL: na captura sem janela, o terminal desenhado pela GPU sai vazio.
    browser = p.chromium.launch(channel="chrome", args=["--disable-3d-apis"])
    page = browser.new_page(viewport={"width": 1280, "height": 720}, device_scale_factor=1.5)
    page.set_default_timeout(5000)
    page.on("pageerror", lambda e: sys.exit(f"erro na página: {e}"))
    page.goto(f"http://127.0.0.1:{server.server_port}/index.html")
    page.wait_for_timeout(1000)

    def type_command(text):
        page.locator(".xterm:visible").click()
        page.keyboard.type(text + "\r")
        page.wait_for_timeout(400)

    def shot(name):
        page.screenshot(path=out / f"{name}.png")

    def detail(name):
        """Só a parte do terminal que interessa, legível em tamanho pequeno."""
        clip = {"x": 284, "y": 76, "width": 576, "height": 324}
        page.screenshot(path=out / f"{name}.png", clip=clip)

    type_command("show arp")
    row = page.locator(".xterm:visible .xterm-rows > div", has_text="001b.5400.5301").last
    box = row.bounding_box()
    size = page.evaluate(
        "() => { const s = document.querySelector('.xterm-rows span'); "
        "return s.getBoundingClientRect().width / s.textContent.length }"
    )
    page.mouse.move(box["x"] + 45 * size, box["y"] + box["height"] / 2)
    page.wait_for_timeout(900)
    shot("mac")
    detail("mac-detalhe")
    page.mouse.move(5, 700)

    page.get_by_text("LABORATÓRIO").click()
    for name in ("RTR-LAB-02", "SW-LAB-01", "CORE-LAB-01"):
        page.get_by_text(name).locator("visible=true").last.dblclick()
        page.wait_for_timeout(1500)
        if name == "RTR-LAB-02":
            type_command("display bgp peer")
            detail("huawei-detalhe")
        shot(name.lower())
    type_command("show interfaces description")
    shot("principal")
    page.get_by_role("button", name="Comandos").locator("visible=true").click()
    page.wait_for_timeout(500)
    shot("comandos")
    browser.close()

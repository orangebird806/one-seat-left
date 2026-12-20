"""Exercise the offline game review in a fresh local Chrome profile."""
import argparse
import html
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
DEFAULT = ROOT/"docs/AI-ROUND4.html"
WIDTHS = (320, 355, 360, 390, 576, 768, 821, 961, 1280)
SCRIPT = r"""
<script>
try {
 const check = (ok, label) => { if (!ok) throw Error(label); };
 const click = (group, name) => {
   group.querySelector('button[value="'+name+'"]').click();
   check(group.querySelector('[aria-pressed="true"]').value === name, name);
 };
 const layout = () => {
   check(document.documentElement.scrollWidth <= innerWidth, "page overflow");
   for(const el of document.querySelectorAll(".board,.party,.controls,.path,.hand,.sheet,.segments,.tile"))
     check(el.scrollWidth <= el.clientWidth+1, el.className+" overflows by "+(el.scrollWidth-el.clientWidth));
 };
 const names = document.querySelectorAll(".audience");
 check(names.length===2, "missing listeners");
 check($("coverRows").rows.length===7 && $("coverRows").textContent.includes("改选"), "expert control");
 for (const [a, routes] of Object.entries(game.branches)) {
   click(names[a==="guard"?1:0], a);
   for(const g of names)check(g.querySelector('[aria-pressed="true"]').value===a, "listener mismatch");
   check($("audits").rows.length===2 && $("comparison").textContent.includes(people[a]), "wrong audit");
   for (const [b, result] of Object.entries(routes)) {
     click($("choices"),b);
     const total = result.frames.length;
     check(+ $("progress").value===1 && +$("progress").max===total, "first step");
     $("start").click();
     check($("prev").disabled && $("count").textContent === "0 / "+total, "start");
     for(const key of ["actor","target","all"]) {
       $("pov").value=key;
       $("pov").dispatchEvent(new Event("change"));
       for (const [i,p] of game.opening.players.entries()) {
         const cards = $("players").children[i].querySelectorAll(".stone");
         check(cards.length===p.hand.length && p.hand.every((id,j)=>
           +cards[j].dataset.id===(game[key]===i?0:id)), "visibility");
       }
     }
     $("next").click();
     if (b!=="ordinary") check($("move").textContent.includes("反噬"),"missing feint");
     $("prev").click();
     check($("prev").disabled, "previous");
     for(const [i,frame] of result.frames.entries()) {
       $("progress").value=i+1;
       $("progress").dispatchEvent(new Event("input"));
       const rows=$("players").children;
       for(const [j,p] of frame.players.entries()) {
         check(+rows[j].querySelector(".life").textContent===p.hp,"hp");
         check(+rows[j].lastElementChild.textContent===p.score,"score");
         check(rows[j].classList.contains("won")===frame.winners.includes(j),"winner");
       }
     }
     $("start").click();
     $("end").click();
     check($("next").disabled && +$("progress").value===total, "end");
     check($("move").textContent.includes(winners(result.frames.at(-1).winners)), "end caption");
     layout();
   }
 }
 for (const [k,base] of [["table","ordinary"],["both","learned"],["selective","learned"]]) {
   click($("cover"),k);
   for (const [i,row] of Array.from($("coverRows").rows).entries()) {
     check(row.cells[1].textContent === pct(data.hiding.rows[base][i],2), "ordinary share");
     check(row.cells[2].textContent === pct(data.hiding.rows[k][i],2), "hidden share");
   }
   layout();
 }
 for (const [key,group] of Object.entries(data.tables)) {
   click($("sizes"),key);
   check($("performance").textContent===pct(group.share,2), "expert share");
   check(group.levels.every((p,i)=>$("levelsBody").rows[i].cells[1].textContent===p.version), "version");
   layout();
 }
 document.body.textContent="PASSED";
} catch(e) { document.body.textContent = "FAILED "+e; }
</script>
"""


def run(path, browser):
    # Same-origin srcdoc also checks phone widths below Chrome's minimum
    # top-level window size. Don't touch any installed browser profile.
    source = path.read_text(encoding="utf-8")
    assert source.count("</body>") == 1
    assert not any(tag in source for tag in ("<script src=", "<link ", "fetch(", "<iframe"))
    probe = html.escape(source.replace("</body>", SCRIPT+"</body>"), quote=True)
    with tempfile.TemporaryDirectory(prefix="magician-html-") as folder:
        tmp = Path(folder)
        index = tmp/"test.html"
        document = ['<!doctype html><meta charset="utf-8">']
        for width in WIDTHS:
            document.append(f'<iframe width="{width}" height="940" srcdoc="{probe}"></iframe>')
        document.append('''<script>
            window.onload=()=>{
                const frames=Array.from(document.querySelectorAll("iframe"));
                document.body.textContent = frames.map(f=>
                    f.width+" "+f.contentDocument.body.textContent.slice(0,100)).join(" | ");
            };
            </script>''')
        index.write_text("".join(document), encoding="utf-8")
        command = [browser, "--headless", "--disable-gpu", "--hide-scrollbars",
                   "--disable-background-networking", "--no-first-run", "--no-default-browser-check",
                   "--user-data-dir="+str(tmp/"profile"), "--dump-dom", index.as_uri()]
        result = subprocess.run(command, encoding="utf-8", capture_output=True, timeout=120, check=True,
                                env={**os.environ, "XDG_CONFIG_HOME": str(tmp/"config"),
                                     "XDG_CACHE_HOME": str(tmp/"cache")})
        assert all(f"{width} PASSED" in result.stdout for width in WIDTHS), result.stdout[-1800:]
    print("All nine replay branches, hidden hands, ratings and widths passed:", *WIDTHS)


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--browser", default=next((shutil.which(x) for x in
                    ["google-chrome", "chromium", "chromium-browser"] if shutil.which(x)), None))
    ap.add_argument("path", nargs="?", type=Path, default=DEFAULT)
    args = ap.parse_args()
    if not args.browser:
        ap.error("provide --browser with the path to Chrome or Chromium")
    run(args.path, args.browser)

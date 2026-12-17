// Demo della landing. find/fill/finish ricalcano src/logic.rs.
(() => {
  const PREFIX = ":";
  const SHORTCUTS = {
    late: "Ciao, scusa il ritardo nella risposta.\nHo letto tutto con calma.\nTi aggiorno entro domani.",
    ok: "Ricevuto, grazie. Controllo tutto e ti faccio sapere entro domani mattina.",
    addr: "Via dell'Esempio 12, 00100 Roma (RM)",
    piva: "IT00000000000",
    tel: "+39 000 000 0000",
    meet: "Possiamo sentirci {1} alle {2}?",
    vat: "js:vat",
    disc: "js:discount",
  };

  const FUNCTIONS = {
    vat: (amount) => (Number(amount) * 1.22).toFixed(2),
    discount: (rate, price) => (Number(price) * (1 - Number(rate) / 100)).toFixed(2),
  };

  // `typed` è quanto scritto prima dello spazio di conferma
  function find(typed) {
    const at = typed.lastIndexOf(PREFIX);
    if (at < 0) return null;
    const token = typed.slice(at);
    const [base, ...params] = token.slice(PREFIX.length).split("-");
    if (!Object.hasOwn(SHORTCUTS, base)) return null;
    const value = SHORTCUTS[base];
    const erase = token.length + 1;

    if (value.startsWith("js:")) {
      return { text: String(FUNCTIONS[value.slice(3)](...params)), erase, token };
    }
    // un template ha bisogno di parametri, una scorciatoia statica non li accetta
    if (/\{\d+\}/.test(value) === (params.length === 0)) return null;
    const text = params.length ? value.replace(/\{(\d+)\}/g, (_, n) => params[n - 1] ?? "") : value;
    return { text, erase, token };
  }

  function finish(text) {
    const at = text.indexOf("{$}");
    if (at < 0) return { text, back: 0 };
    const after = text.slice(at + 3).replaceAll("{$}", "");
    return { text: text.slice(0, at) + after, back: after.length };
  }

  const pad = document.getElementById("pad");
  const status = document.getElementById("status");
  const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
  let run = 0; // cambia per interrompere la digitazione automatica

  function say(message, hit = false) {
    status.textContent = message;
    status.classList.toggle("hit", hit);
  }

  function expand() {
    const caret = pad.selectionStart;
    if (pad.value[caret - 1] !== " ") return;
    const before = pad.value.slice(0, caret - 1);
    const match = find(before.slice(before.lastIndexOf("\n") + 1).slice(-256));
    if (!match) {
      if (before.endsWith(PREFIX) || /:\S+$/.test(before)) say("Sigla non riconosciuta: il testo resta com'è.");
      return;
    }
    const { text, back } = finish(match.text);
    pad.setRangeText(text, caret - match.erase, caret, "end");
    const end = pad.selectionStart - back;
    pad.setSelectionRange(end, end);
    pad.scrollTop = pad.scrollHeight;
    say(`${match.token} → ${text.length} caratteri`, true);
  }

  async function type(shortcut, focus) {
    const mine = ++run;
    if (focus) pad.focus({ preventScroll: true });
    if (pad.value && !pad.value.endsWith("\n")) pad.value += "\n";
    pad.setSelectionRange(pad.value.length, pad.value.length);
    say("Sto digitando…");
    for (const char of shortcut + " ") {
      if (!calm) await new Promise((done) => setTimeout(done, char === " " ? 420 : 90));
      if (mine !== run) return;
      pad.setRangeText(char, pad.selectionStart, pad.selectionEnd, "end");
      pad.scrollTop = pad.scrollHeight;
    }
    expand();
  }

  pad.addEventListener("input", (event) => {
    run++;
    if (!event.inputType?.startsWith("delete")) expand();
  });
  pad.addEventListener("pointerdown", () => run++);
  pad.addEventListener("keydown", () => run++);

  for (const chip of document.querySelectorAll("[data-try]")) {
    chip.addEventListener("click", () => type(chip.dataset.try, true));
  }
  document.getElementById("clear").addEventListener("click", () => {
    run++;
    pad.value = "";
    pad.focus({ preventScroll: true });
    say("Tocca a te: scrivi una sigla e premi spazio.");
  });

  // una dimostrazione iniziale, solo se nessuno sta già scrivendo
  setTimeout(() => {
    if (run === 0 && !pad.value) type(":late", false);
  }, 900);
})();

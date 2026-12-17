# Text Expander

Scrivi una sigla, premi spazio, e al suo posto compare il testo completo.

Text Expander è una piccola utility per Windows scritta in Rust.
Resta nella tray e sostituisce le tue scorciatoie mentre scrivi, in qualsiasi programma.

```
:late␣   →   Ciao, scusa il ritardo nella risposta.
             Ho letto tutto con calma.
             Ti aggiorno entro domani.
```

## Caratteristiche

- Funziona in qualsiasi programma: email, chat, editor, browser.
- Un solo file `.exe`, senza installazione e senza dipendenze.
- Parametri nelle scorciatoie: `:meet-lunedì-15.00`.
- Posizione del cursore dopo l'espansione, con `{$}`.
- Funzioni JavaScript per testi calcolati: `:vat-100` → `122.00`.
- La configurazione si ricarica da sola: modifichi, salvi e riprovi.
- Si mette in pausa con un clic dall'icona nella tray.

## Requisiti

- Windows 10 o 11.
- Per compilare: [Rust](https://www.rust-lang.org/tools/install) con la toolchain MSVC.

## Download

Scarica `text-expander.exe` dall'[ultima release](https://github.com/JaxonRailey/rust-text-expander/releases/latest) e avvialo.
Al primo avvio crea `config.json` e `functions.js` accanto a sé.

Windows SmartScreen può mostrare un avviso, perché l'exe non ha una firma Authenticode.
Scegli «Ulteriori informazioni» e poi «Esegui comunque».

## Compilare dal codice

Clona il repository, poi compila dalla sua cartella:

```powershell
git clone https://github.com/JaxonRailey/rust-text-expander.git
cd rust-text-expander
cargo build --release
```

L'eseguibile è in `target\release\text-expander.exe`.

Avvialo in uno di questi modi:

- **`run.bat`**: usa i file della cartella `config/` del progetto.
- **Doppio clic sull'exe**: usa `config.json` e `functions.js` accanto all'exe.
  Se mancano, li crea con la configurazione di esempio.
- **Da riga di comando**: `text-expander.exe <cartella>` usa i file di quella cartella.

## Uso

Scrivi il prefisso (`:`), il nome della scorciatoia e premi **spazio**.

| Scrivi | Ottieni |
| --- | --- |
| `:thanks␣` | Grazie mille e a presto! |
| `:hello-Marco␣` | Ciao Marco, … con il cursore pronto nel mezzo |
| `:meet-lunedì-15.00␣` | Possiamo sentirci lunedì alle 15.00? |
| `:sum-3-4-5␣` | 12 |
| `:disc-20-150␣` | 120.00 |

Il menu dell'icona nella tray ha queste voci:

- **Attivo**: abilita o mette in pausa l'espansione.
- **Apri configurazione**: apre `config.json`.
- **Apri funzioni**: apre `functions.js`.
- **Controlla aggiornamenti**: cerca una versione nuova.
- **Esci**: chiude il programma.

## Configurazione

Le scorciatoie sono in `config.json`:

```json
{
  "prefix": ":",
  "shortcuts": {
    "mail": "tu@example.com",
    "late": "Ciao, scusa il ritardo.\nTi aggiorno entro domani.",
    "hello": "Ciao {1},\n\n{$}\n\nA presto",
    "vat": "js:vat"
  }
}
```

| Sintassi | Significato |
| --- | --- |
| `\n` | Va a capo. |
| `{$}` | Qui resta il cursore. Se ce n'è più d'uno, vale il primo. |
| `{1}`, `{2}` | Parametri, scritti dopo la sigla e separati da trattini. |
| `js:nome` | Chiama la funzione `nome` di `functions.js`. |

I parametri non possono contenere spazi, trattini o il prefisso.

La configurazione di esempio contiene:

- **I tuoi dati**: firma, email, telefono, indirizzo, partita IVA. Sostituisci i valori di esempio con i tuoi.
- **Messaggi pronti**: conferme, saluti, appuntamenti, fuori ufficio.
- **Prompt per assistenti AI**: riassumere, correggere, tradurre, semplificare un testo.
- **Calcoli**: somma, IVA e sconto.

## Funzioni JavaScript

Per i testi che cambiano, collega una scorciatoia a una funzione in `functions.js`:

```js
// :double-21  ->  42
function double(n) {
  return String(Number(n) * 2);
}
```

```json
"double": "js:double"
```

- I parametri arrivano come stringhe.
- La funzione restituisce il testo da inserire.
- Se restituisce `undefined`, non succede nulla.
- Il motore è [QuickJS](https://bellard.org/quickjs/), incluso nell'exe. Le API di Node (`require`, `fs`, `fetch`) non esistono.
- L'aliquota IVA si cambia nella costante `VAT_RATE`, in cima al file.

## Privacy

Per riconoscere le sigle il programma deve leggere la tastiera. Ecco cosa fa:

- Tiene in memoria solo gli ultimi 256 caratteri digitati, e mai su disco.
- Si collega a internet solo quando scegli **Controlla aggiornamenti**.
- Installa un aggiornamento solo dopo la tua conferma e solo se la firma digitale è valida.
- Incolla il testo passando dagli appunti, poi rimette il testo che c'era prima.
- Le espansioni non entrano nella cronologia degli appunti (Win+V).

**Attenzione**: se negli appunti hai un'immagine o un file, l'espansione li sostituisce.

## Licenza

[MIT](LICENSE)

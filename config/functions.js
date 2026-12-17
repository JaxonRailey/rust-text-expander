// Funzioni richiamabili dalle scorciatoie.
//
// In config.json il valore "js:nome" chiama la funzione "nome".
// I parametri dopo i trattini sono gli argomenti, sempre stringhe.
// La funzione restituisce il testo da inserire.
// Se restituisce undefined non succede nulla.
//
// Il motore è QuickJS. Le API di Node e Intl non esistono.
//
// Come aggiungere una funzione:
//   1. Scrivila qui sotto, ad esempio:
//        function double(n) { return String(toNumber(n) * 2); }
//   2. Collegala in config.json:  "double": "js:double"
//   3. Salva e prova:  :double-21  ->  42

// Aliquota IVA in percentuale: cambiala qui se serve.
const VAT_RATE = 22;

// toglie gli errori di arrotondamento: 0.1 + 0.2 -> 0.3
const round = (n) => Math.round(n * 1e10) / 1e10;

// accetta anche la virgola decimale: "2,5" -> 2.5
const toNumber = (text) => parseFloat(String(text).replace(",", "."));

// :sum-3-4-5  ->  12
function sum(...numbers) {
  if (numbers.length === 0) return;
  const total = numbers.reduce((acc, n) => acc + toNumber(n), 0);
  if (Number.isNaN(total)) return;
  return String(round(total));
}

// :vat-100  ->  122.00  (importo con IVA)
function vat(amount) {
  const result = toNumber(amount) * (1 + VAT_RATE / 100);
  if (Number.isNaN(result)) return;
  return result.toFixed(2);
}

// :disc-20-150  ->  120.00  (150 scontato del 20%)
function discount(rate, price) {
  const result = toNumber(price) * (1 - toNumber(rate) / 100);
  if (Number.isNaN(result)) return;
  return result.toFixed(2);
}

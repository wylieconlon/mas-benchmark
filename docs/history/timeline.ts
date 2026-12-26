// Draws timeline.svg from engines.csv: node docs/history/timeline.ts (Node 23.6 or newer)
// One square per engine, stacked by the year it began. At 360 px wide the smallest words are still about 10 px.
import { readFileSync, writeFileSync } from 'node:fs';

const here = new URL('.', import.meta.url);
const TESTED = ['Forge', 'XMage', 'wingedsheep/argentum-engine', 'Ironsmith', 'phase', 'HexDek', 'joCaldwell/mtg-ecosystem', 'TylerGauntlett/commander-blitz', 'AceVik/baylee', 'shaggy806/deckblitz', 'gorge', 'gaussian', 'RustyForge', 'DorkSoul/Aetherhub', 'zenith505/commander_clash', 'Donvenneas/spellbook-table', 'TomasGranda/kitchen-table-mtg'];
// Have rules for Commander with more than two players, or part of them, and couldn't take all three tests (docs/history.md).
const POSSIBLE = ['Majik-Gaming/majik', 'SA-engine', 'cyngerian/scutemob', 'MTG-Ichor', 'arcana', 'Baldugar/mtg-forge-ts', 'VIXAL-OS/discord-mtg-bot', 'parun-mtg/parun', 'msmorgan/sylex', 'szymonrychu/magic-cards-model', 'mtg-sim', 'cantrip-rs/cantrip-rs', 'abebdm/resolve', 'Kiln', 'wowseer/forge-rules-rs', 'Natheddai/mtg-engine', 'lfrati/karn.exe', 'statikana/magic-engine', 'pfrances/mtg-engine', 'PASDSALT/preme', 'yevbar/witchcraft', 'PeteyMHN/cedh-lab'];
const COLORS = { tested: '#257de0', possible: '#cc6f0c', other: '#cfcfcf' };
// One quoted field at most (source), so a comma inside quotes is the only case to keep.
const rows = readFileSync(new URL('engines.csv', here), 'utf8').trim().split('\n').slice(1)
  .map((line) => (line.match(/"[^"]*"|[^,]+|(?<=,)(?=,|$)/g) ?? []))
  .map((cells) => ({ name: cells[0], start: Date.parse(cells[1]), end: Date.parse(cells[2]) }))
  .map((r) => ({ ...r, kind: TESTED.includes(r.name) ? 'tested' : POSSIBLE.includes(r.name) ? 'possible' : 'other' }) as const)
  .sort((a, b) => a.start - b.start || a.end - b.end);
const missing = [...TESTED, ...POSSIBLE].filter((name) => !rows.some((r) => r.name === name));
if (missing.length || rows.some((r) => !(r.end >= r.start))) throw Error(`engines.csv: missing ${missing} or a bad row`);

const [W, H, LEFT, BASE, COLUMN, SQUARE, ACROSS] = [640, 300, 14, 268, 25.6, 8, 3];
const [FIRST, LAST] = [2003, 2026];
const yearOf = (t: number) => new Date(t).getUTCFullYear();
const left = (year: number) => LEFT + (year - FIRST) * COLUMN;
const ORDER = ['tested', 'possible', 'other'] as const;
const squares: string[] = [];
const names: string[] = [];
const topOf = (year: number) => BASE - 4 - Math.ceil(rows.filter((r) => yearOf(r.start) === year).length / ACROSS) * SQUARE;
for (let year = FIRST; year <= LAST; year++) {
  const group = rows.filter((r) => yearOf(r.start) === year).sort((a, b) => ORDER.indexOf(a.kind) - ORDER.indexOf(b.kind));
  group.forEach((r, i) => squares.push(`<rect x="${(left(year) + (i % ACROSS) * SQUARE).toFixed(1)}" y="${BASE - 4 - (Math.floor(i / ACROSS) + 1) * SQUARE}" width="${SQUARE - 1}" height="${SQUARE - 1}" fill="${COLORS[r.kind]}"/>`));
  const tested = group.filter((r) => r.kind === 'tested');
  if (year < LAST && tested.length) names.push(`<text x="${(left(year) + 11).toFixed(1)}" y="${Math.min(topOf(year), topOf(year + 1)) - 7}" text-anchor="middle" fill="#1c62b5" font-weight="700">${tested.map((r) => r.name).join(', ')}</text>`);
}
const latest = rows.filter((r) => yearOf(r.start) === LAST);
const count = (kind: string) => rows.filter((r) => r.kind === kind).length;
// gorge and dirac share one repository, so 18 tested engines are 17 squares.
const legend = ([['tested', `${count('tested') + 1} tested`], ['possible', `${count('possible')} may play four-player Commander`], ['other', `${count('other')} others`]] as const)
  .map(([kind, words], i) => `<rect x="${LEFT}" y="${79 + i * 24}" width="13" height="13" fill="${COLORS[kind]}"/><text x="${LEFT + 21}" y="${91 + i * 24}">${words}</text>`);
const YEARS = [2004, 2008, 2012, 2016, 2020, 2024, 2026];
writeFileSync(new URL('timeline.svg', here), `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}" font-family="system-ui, -apple-system, 'Segoe UI', Helvetica, Arial, sans-serif" font-size="17" fill="#5c5c5c">
<title>Timeline of ${rows.length} open source Magic engines, by the year each one began</title>
<rect width="${W}" height="${H}" fill="#ffffff"/>
<text x="${LEFT}" y="32" font-size="25" font-weight="700" fill="#191919">Timeline of ${rows.length} open source Magic engines</text>
<text x="${LEFT}" y="57">Each square is one engine, in the year it began.</text>
${legend.join('\n')}
<path d="M${LEFT} ${BASE}H${W - LEFT}" stroke="#7a7a7a" stroke-width="1.5"/>
${YEARS.map((year) => `<text x="${(left(year) + 11).toFixed(1)}" y="${BASE + 21}" text-anchor="middle" fill="#191919">${year}</text>`).join('\n')}
<text x="${left(LAST) + 11}" y="${topOf(LAST) - 7}" text-anchor="middle" font-weight="700" fill="#191919">${latest.length}</text>
<g>
${squares.join('\n')}
</g>
${names.join('\n')}
</svg>
`);

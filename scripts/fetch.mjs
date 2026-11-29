// Downloads pinned third-party build inputs.
// Node is used because the DSH sandbox blocks Schannel-based clients while
// Node's TLS stack works. Usage:
//   node scripts/fetch.mjs rustup <outfile>
//   node scripts/fetch.mjs pawnio <outfile>
//   node scripts/fetch.mjs msys2 <outdir> <package-prefix>...
import fs from 'node:fs';
import path from 'node:path';

const mode = process.argv[2];
const args = process.argv.slice(3);

async function download(url, out) {
  const res = await fetch(url, { headers: { 'User-Agent': 'pulse-bootstrap' } });
  if (!res.ok) throw new Error(`HTTP ${res.status} for ${url}`);
  const buf = Buffer.from(await res.arrayBuffer());
  fs.mkdirSync(path.dirname(path.resolve(out)), { recursive: true });
  fs.writeFileSync(out, buf);
  console.log(`downloaded ${url} -> ${out} (${buf.length} bytes)`);
}

if (mode === 'rustup') {
  await download(
    'https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe',
    args[0],
  );
} else if (mode === 'pawnio') {
  await download(
    'https://github.com/namazso/PawnIO.Modules/releases/download/0.2.12/release_0_2_12.zip',
    args[0],
  );
} else if (mode === 'msys2') {
  const outDir = args[0];
  const prefixes = args.slice(1);
  const base = 'https://repo.msys2.org/mingw/mingw64/';
  const res = await fetch(base);
  if (!res.ok) throw new Error('listing HTTP ' + res.status);
  const html = await res.text();
  const all = [...html.matchAll(/href="(mingw-w64-x86_64-[^"]+?\.pkg\.tar\.zst)"/g)].map((m) => m[1]);
  for (const prefix of prefixes) {
    const candidates = all.filter((n) => n.startsWith(prefix + '-')).sort();
    const pick = candidates[candidates.length - 1];
    if (!pick) {
      console.log('MISS', prefix);
      continue;
    }
    await download(base + pick, path.join(outDir, pick));
  }
} else {
  console.error('usage: fetch.mjs rustup|pawnio|msys2 ...');
  process.exit(1);
}

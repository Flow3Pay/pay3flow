#!/usr/bin/env node
// Derives the treasury signing key for one chain from an operator mnemonic.
//
// Usage: node scripts/mnemonic-to-key.mjs <chain> "word1 word2 ..."
//        node scripts/mnemonic-to-key.mjs <chain>          (mnemonic on stdin)
//
// The printed key is the one the wallet app itself holds, so the treasury
// address is the operator's existing wallet instead of a new one:
//   ethereum  m/44'/60'/0'/0/0   default account of the EVM wallet
//   solana    m/44'/501'/0'/0'   Phantom/Trust default account
//   near      m/44'/397'/0'      NEAR implicit account
//   ton       m/44'/607'/0'      Trust Wallet TON key; the backend publishes
//                                the V4R2 address of that key
// Non-EVM chains derive with SLIP-0010 ed25519, which only supports hardened
// indices; every path above is fully hardened.
import { createHmac } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
const req = createRequire(join(HERE, '..', 'pay3flow-svelte-frontend', 'package.json'));
const { mnemonicToSeedSync } = req('@scure/bip39');
const { HDKey } = req('@scure/bip32');

const PATHS = {
  ethereum: "m/44'/60'/0'/0/0",
  solana: "m/44'/501'/0'/0'",
  near: "m/44'/397'/0'",
  ton: "m/44'/607'/0'",
};
const ALIASES = {
  evm: 'ethereum',
  eth: 'ethereum',
  sol: 'solana',
  toncoin: 'ton',
};

function parsePath(path) {
  return path
    .split('/')
    .slice(1)
    .map((part) => {
      if (!part.endsWith("'")) {
        throw new Error(`derivation path ${path} must be fully hardened`);
      }
      return Number(part.slice(0, -1)) + 0x80000000;
    });
}

// SLIP-0010 ed25519 private parent -> child derivation.
function slip10(seed, path) {
  let digest = createHmac('sha512', Buffer.from('ed25519 seed')).update(seed).digest();
  let key = digest.subarray(0, 32);
  let chain = digest.subarray(32);
  for (const index of parsePath(path)) {
    const data = Buffer.alloc(37);
    key.copy(data, 1);
    data.writeUInt32BE(index, 33);
    digest = createHmac('sha512', chain).update(data).digest();
    key = digest.subarray(0, 32);
    chain = digest.subarray(32);
  }
  return Buffer.from(key);
}

const chainArg = (process.argv[2] || '').trim().toLowerCase();
if (!chainArg) {
  console.error('usage: mnemonic-to-key.mjs <chain> [mnemonic]');
  console.error(`chains: ${Object.keys(PATHS).join(', ')}`);
  process.exit(2);
}
const chain = ALIASES[chainArg] || chainArg;
if (!PATHS[chain]) {
  console.error(`unknown chain "${chainArg}"; chains: ${Object.keys(PATHS).join(', ')}`);
  process.exit(2);
}

let mnemonic = process.argv.slice(3).join(' ').trim();
if (!mnemonic) {
  mnemonic = readFileSync(0, 'utf8').trim();
}
if (!mnemonic) {
  console.error('mnemonic required');
  process.exit(2);
}

const seed = Buffer.from(mnemonicToSeedSync(mnemonic));
const key =
  chain === 'ethereum'
    ? Buffer.from(HDKey.fromMasterSeed(seed).derive(PATHS[chain]).privateKey)
    : slip10(seed, PATHS[chain]);
if (key.length !== 32) {
  console.error(`derived key for ${chain} has ${key.length} bytes, expected 32`);
  process.exit(3);
}

process.stdout.write(key.toString('hex'));

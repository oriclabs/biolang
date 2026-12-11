// Runs a handful of checks through @biolang/react-native when it starts,
// shows each, and logs one line, `BIOLANG_CHECK PASS ...` or
// `BIOLANG_CHECK FAIL ...` (console.warn, which a release build still logs:
// logcat tag ReactNativeJS on Android, the unified log on iOS), for CI to
// read.

import React, { useEffect, useState } from 'react';
import { ScrollView, StatusBar, StyleSheet, Text, View } from 'react-native';
import {
  BioLang,
  BioLangError,
  type BioOpaqueValue,
  BioSequenceValue,
  dna,
  table,
  version,
} from '@biolang/react-native';

type Check = { name: string; ok: boolean; detail: string };

async function runChecks(): Promise<Check[]> {
  const checks: Check[] = [];
  const check = async (name: string, body: () => unknown | Promise<unknown>, expect: (got: any) => boolean) => {
    try {
      const got = await body();
      checks.push({ name, ok: expect(got), detail: show(got) });
    } catch (e) {
      checks.push({ name, ok: false, detail: `threw ${String(e)}` });
    }
  };

  const printed: string[] = [];
  const bl = await BioLang.create({ onOutput: (text) => printed.push(text) });
  try {
    await check('engine version', () => version(), (v) => /^\d+\.\d+\.\d+/.test(v));
    await check('gc_content', () => bl.gcContent(dna('ATGCGC')), (v) => Math.abs(v - 2 / 3) < 1e-12);
    await check(
      'reverse_complement gives DNA',
      () => bl.reverseComplement(dna('ATGCCA')),
      (v) => v instanceof BioSequenceValue && v.kind === 'dna' && v.data === 'TGGCAT',
    );
    await check(
      'module import',
      () => bl.evalValue('import "statistics" as stat\nstat.bonferroni([0.01, 0.02])'),
      (v) => JSON.stringify(v) === '[0.02,0.04]',
    );
    await check('a 64-bit Int stays exact', () => bl.evalValue('2 ** 62'), (v) => v === 2n ** 62n);
    await check('a table goes in', () => bl.nrow(table(['gene', 'n'], [['TP53', 1], ['MYC', 2]])), (v) => v === 2);
    await check(
      'a variant goes back by its handle, until it is released',
      () => {
        const variant = bl.evalValue('variant("chr1", 100, "A", "G")') as BioOpaqueValue;
        const snp = bl.isSnp(variant);
        bl.release(variant);
        try {
          bl.isSnp(variant);
          return 'not released';
        } catch (e) {
          return `${snp} ${e instanceof BioLangError ? e.kind : String(e)}`;
        }
      },
      (v) => v === 'true ArgumentError',
    );
    await check(
      'printing reaches onOutput',
      () => {
        bl.println('from the engine');
        return printed.join('');
      },
      (v) => v === 'from the engine\n',
    );
    await check(
      'an error has its kind',
      () => {
        try {
          bl.evalValue('1 + nope');
          return 'no error';
        } catch (e) {
          return e instanceof BioLangError ? e.kind : String(e);
        }
      },
      (v) => v === 'NameError',
    );
    await check(
      'an async call can be interrupted',
      async () => {
        const running = bl.evalValueAsync('let n = 0\nwhile true { n = n + 1 }');
        setTimeout(() => bl.interrupt(), 300);
        try {
          await running;
          return 'not stopped';
        } catch (e) {
          return e instanceof BioLangError ? e.kind : String(e);
        }
      },
      (v) => v === 'Interrupted',
    );
    await check('the session goes on', () => bl.callValueAsync('len', [[1, 2, 3]]), (v) => v === 3);
  } finally {
    bl.dispose();
  }
  return checks;
}

function show(value: unknown): string {
  if (typeof value === 'bigint') return `${value}n`;
  if (value instanceof BioSequenceValue) return `${value.kind}"${value.data}"`;
  try {
    return JSON.stringify(value, (_, v) => (typeof v === 'bigint' ? `${v}n` : v)) ?? String(value);
  } catch {
    return String(value);
  }
}

export default function App() {
  const [checks, setChecks] = useState<Check[] | null>(null);

  useEffect(() => {
    runChecks()
      .catch((e) => [{ name: 'opening a session', ok: false, detail: `threw ${String(e)}` }])
      .then((done) => {
        const passed = done.every((c) => c.ok);
        console.warn(`BIOLANG_CHECK ${passed ? 'PASS' : 'FAIL'} ${JSON.stringify(done)}`);
        setChecks(done);
      });
  }, []);

  return (
    <View style={styles.screen}>
      <StatusBar barStyle="dark-content" />
      <Text style={styles.title}>BioLang in React Native</Text>
      {checks === null ? (
        <Text>Running…</Text>
      ) : (
        <ScrollView>
          {checks.map((c) => (
            <Text key={c.name} style={c.ok ? styles.ok : styles.wrong}>
              {c.ok ? 'ok' : 'WRONG'} {c.name}: {c.detail}
            </Text>
          ))}
        </ScrollView>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, paddingTop: 64, paddingHorizontal: 16, backgroundColor: '#fff' },
  title: { fontSize: 20, fontWeight: '600', marginBottom: 12 },
  ok: { color: '#1a7f37', marginBottom: 6 },
  wrong: { color: '#cf222e', marginBottom: 6 },
});

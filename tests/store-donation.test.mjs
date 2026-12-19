import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import { resolve, join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { build } from 'esbuild';

test('About omits donations in Store builds for every language and retains them in direct builds', async () => {
  await mkdir('artifacts', { recursive: true });
  const output = await mkdtemp(resolve('artifacts/about-regression-'));
  try {
    for (const store of [false, true]) {
      const file = join(output, store ? 'store.mjs' : 'direct.mjs');
      await build({
        stdin: {
          contents: `export { default as About } from './src/components/About';
            export { initI18n } from './src/i18n';
            export { createElement } from 'react';
            export { renderToStaticMarkup } from 'react-dom/server';`,
          resolveDir: process.cwd(), loader: 'tsx',
        },
        bundle: true, platform: 'node', format: 'esm', packages: 'external',
        jsx: 'automatic', minify: true, outfile: file,
        define: {
          'import.meta.env.VITE_MOUZI_MSIX_TEST': '"0"',
          'import.meta.env.VITE_MOUZI_MSIX_STORE': JSON.stringify(store ? '1' : '0'),
        },
      });
      const { About, initI18n, createElement, renderToStaticMarkup } = await import(pathToFileURL(file).href);
      for (const lang of ['en', 'pl', 'de', 'fr', 'es', 'it', 'ru', 'uk', 'ja', 'vi', 'zh-CN']) {
        await initI18n(lang);
        const html = renderToStaticMarkup(createElement(About));
        assert.equal(html.includes('Ko-fi'), !store, `${lang}: donation control`);
        assert.equal(html.includes('bg-[#ff5e5b]'), !store, `${lang}: donation panel`);
        assert.ok(html.includes('github.com/hsr88'), `${lang}: author attribution retained`);
      }
    }
  } finally {
    await rm(output, { recursive: true, force: true });
  }
});

// SPDX-License-Identifier: Apache-2.0
// Ladle component catalogue: bun run catalog (dev) / bun run catalog:build.
export default {
  stories: 'src/**/*.stories.tsx',
  outDir: 'catalog-dist',
  viteConfig: '.ladle/vite.config.ts',
  defaultStory: 'design-system--tokens',
  addons: { theme: { enabled: false }, width: { enabled: true } },
};

// SPDX-License-Identifier: Apache-2.0
// Vite config for the Ladle catalogue only (the app's config builds two HTML pages).
import { defineConfig } from 'vite';
import tailwindcss from '@tailwindcss/vite';

export default defineConfig({
  plugins: [tailwindcss()],
});

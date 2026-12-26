// Asks the original app what it makes of HTML files before it shows them, and which addresses their pages may go to. The
// Rust client has to do the same: see paseo-html-preview/tests/original.rs.
//
//   node record-html-preview.mjs <Paseo's source, at the version of the port> <file>

import { writeFileSync } from "node:fs";

import { buildApp } from "./original-app.mjs";

const [source, file] = process.argv.slice(2);
const app = await buildApp(source, `
  export { withPreviewCsp } from "@/file-panels/html-preview-csp";
  export { htmlPreviewNavigationKind } from "@/file-panels/html-preview-navigation";
`, {});

const pages = [
  "", "<h1>Plan</h1>", "\uFEFF<!doctype html><p>x</p>", "\uFEFF\uFEFFtwice", " \uFEFFlater",
  "<!-- a --!><!doctype html \"'><script>location='https://example.com'</script>",
  "<meta http-equiv='Content-Security-Policy' content=\"default-src *\">", "ä 日本 👩‍👩‍👧 % # ? & + = ; ' ( ) * ! ~ \r\n\t\u0000\u007F",
];
const addresses = [
  "", "about:blank", "about:srcdoc", "about:blank#a", "about:srcdoc#a", "about:blank?a", "about:Blank", "about:config",
  "https://example.com", "http://example.com/#a", "data:text/html,x", "file:///etc/hosts", "javascript:1", "blob:null/1", "#a", "mailto:a@example.com",
];
const lines = [
  ...pages.map((html) => {
    const page = app.withPreviewCsp(html);
    return { html, page, address: `data:text/html;charset=utf-8,${encodeURIComponent(page)}` };
  }),
  ...addresses.map((goes) => ({ goes, kind: app.htmlPreviewNavigationKind(goes) })),
];
writeFileSync(file, lines.map((line) => `${JSON.stringify(line)}\n`).join(""));

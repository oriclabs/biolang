import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";

test.use({ viewport: { width: 1440, height: 900 } });

// A bgzipped VCF of 50 records, made by bl 1.9.1 (shared with the npm browser checks).
const callsVcf = readFileSync(fileURLToPath(new URL("../../npm/tests-browser/fixtures/calls.vcf.gz", import.meta.url)));

async function openWorkspace(page: Page) {
  await page.goto("http://127.0.0.1:1420");
  await page.locator(".workspace-welcome").getByRole("button", { name: "Open Browser Workspace" }).click();
}

async function importData(page: Page, files: Array<{ name: string; buffer: Buffer }>) {
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "File", exact: true }).click();
  await page.getByRole("menuitem", { name: "Import Data..." }).click();
  await (await chooser).setFiles(files.map((file) => ({ ...file, mimeType: "application/octet-stream" })));
}

test("a compressed VCF is kept as binary, read by BioLang, and the index question can be switched off", async ({ page }) => {
  await openWorkspace(page);
  await importData(page, [{ name: "calls.vcf.gz", buffer: callsVcf }]);

  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toContainText("Add the index for calls.vcf.gz?");
  await dialog.getByLabel("Don't ask again").check();
  await dialog.getByRole("button", { name: "Continue without" }).click();
  await expect(dialog).toBeHidden();
  expect(await page.evaluate(() => localStorage.getItem("biolang.workbench.ask-index"))).toBe("no");

  // The file opens as a description, not as garbled text.
  await expect(page.getByText("Compressed VCF variants, 379 bytes")).toBeVisible();
  await expect(page.getByText('read_vcf("data/calls.vcf.gz")')).toBeVisible();

  // BioLang reads the very bytes that were imported, from the worker.
  await page.locator('.tree-row[data-path="analysis.bl"]').click();
  await page.locator(".monaco-editor").first().click();
  await page.keyboard.press("Control+A");
  await page.keyboard.insertText('println("records", len(read_vcf("data/calls.vcf.gz")))\n');
  await page.getByLabel("Run active BioLang file").click();
  await expect(page.locator(".output-view")).toContainText("records 50", { timeout: 20_000 });

  // Once switched off, the question is not asked again.
  await importData(page, [{ name: "more.vcf.gz", buffer: callsVcf }]);
  await expect(page.locator('.tree-row[data-path="data/more.vcf.gz"]')).toBeVisible();
  await expect(dialog).toBeHidden();
});

test("the chosen index is saved where BioLang looks for it, and an imported index stops the question", async ({ page }) => {
  await openWorkspace(page);
  await importData(page, [{ name: "calls.vcf.gz", buffer: callsVcf }]);

  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toContainText("With its index (.tbi)");
  const chooser = page.waitForEvent("filechooser");
  await dialog.getByRole("button", { name: "Choose index file" }).click();
  await (await chooser).setFiles({ name: "whatever-name.tbi", mimeType: "application/octet-stream", buffer: Buffer.from([0x1f, 0x8b]) });
  await expect(page.locator('.tree-row[data-path="data/calls.vcf.gz.tbi"]')).toBeVisible();

  // A file imported together with its index is not asked about.
  await importData(page, [
    { name: "paired.vcf.gz", buffer: callsVcf },
    { name: "paired.vcf.gz.tbi", buffer: Buffer.from([0x1f, 0x8b]) },
  ]);
  await expect(page.locator('.tree-row[data-path="data/paired.vcf.gz.tbi"]')).toBeVisible();
  await expect(dialog).toBeHidden();
});

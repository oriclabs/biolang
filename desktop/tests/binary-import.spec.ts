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

test("files a script writes appear in the workspace, kept as text or binary, for the next run", async ({ page }) => {
  await openWorkspace(page);
  await page.evaluate(() => localStorage.setItem("biolang.workbench.ask-index", "no"));
  await importData(page, [{ name: "calls.vcf.gz", buffer: callsVcf }]);
  await expect(page.locator('.tree-row[data-path="data/calls.vcf.gz"]')).toBeVisible();

  const run = async (source: string) => {
    await page.locator('.tree-row[data-path="analysis.bl"]').click();
    await page.locator(".monaco-editor").first().click();
    await page.keyboard.press("Control+A");
    await page.keyboard.insertText(source);
    await page.getByLabel("Run active BioLang file").click();
  };

  await run('write_text("results/note.txt", "hello from BioLang")\nwrite_vcf(read_vcf("data/calls.vcf.gz"), "results/copy.vcf.gz")\nprintln("wrote")\n');
  await expect(page.locator(".output-view")).toContainText("Process completed", { timeout: 20_000 });
  await expect(page.locator('.tree-row[data-path="results/note.txt"]')).toBeVisible();
  await expect(page.locator('.tree-row[data-path="results/copy.vcf.gz"]')).toBeVisible();

  // The compressed copy was kept as bytes: a later run reads it back whole.
  await run('println("copied", len(read_vcf("results/copy.vcf.gz")))\n');
  await expect(page.locator(".output-view")).toContainText("copied 50", { timeout: 20_000 });

  // Written as ./results/..., stopped, and run again: the file is still read.
  await run('write_vcf(read_vcf("data/calls.vcf.gz"), "./results/third.vcf.gz")\nprintln("third written")\nwhile true { 1 }\n');
  // The job's output shows when it ends; the file shows as soon as it is written.
  await expect(page.locator('.tree-row[data-path="results/third.vcf.gz"]')).toBeVisible({ timeout: 20_000 });
  await page.getByLabel("Stop running job").click();
  await run('println("after stop", len(read_vcf("results/third.vcf.gz")), len(read_vcf("results/copy.vcf.gz")))\n');
  await expect(page.locator(".output-view")).toContainText("after stop 50 50", { timeout: 30_000 });

  // The text file opens in the editor with what the script wrote.
  await page.locator('.tree-row[data-path="results/note.txt"]').click();
  await expect(page.locator(".monaco-editor").first()).toContainText("hello from BioLang");
});

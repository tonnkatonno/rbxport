import { expect, test } from "@playwright/test";

/**
 * Generate Stems and Remove Stems in the track list's right-click menu: this
 * application's own rows, for a CDJ with the Stems firmware mod.
 */
test("Generate Stems and Remove Stems run on every selected track", async ({ page }) => {
  await page.goto("/");
  const rows = page.getByRole("row").filter({ has: page.getByRole("gridcell") });
  const status = page.getByRole("contentinfo");
  const choose = async (row: number, name: string) => {
    await rows.nth(row).click({ button: "right" });
    await page.getByRole("menuitem", { name }).click();
  };

  await rows.nth(2).click();
  await rows.nth(5).click({ modifiers: ["Shift"] });
  await rows.nth(3).click({ button: "right" });
  const menu = page.getByRole("menu", { name: "Track", exact: true });
  await expect(menu.getByRole("menuitem")).toContainText(["Analyze Track", "Generate Stems", "Remove Stems", "Analysis Lock"]);
  await page.screenshot({ path: test.info().outputPath("menu.png") });
  await menu.getByRole("menuitem", { name: "Generate Stems" }).click();
  await expect(status).toContainText("Stems ready: 4. Exporting a track to a USB takes its stems along.");

  await choose(4, "Remove Stems");
  await expect(status).toContainText("Tracks whose stems no longer go to USBs: 4.");

  // A row outside the selection is the one the menu acts on.
  await choose(8, "Generate Stems");
  await expect(status).toContainText("Stems ready: 1.");
});

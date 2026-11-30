import { fireEvent, screen, within } from "@testing-library/react";

import { flush } from "./fakeWorkspace";

/** Opens the popover of the bell in the sidebar footer. */
export async function openNotifications(): Promise<HTMLElement> {
  fireEvent.click(screen.getByTestId("notifications-button"));
  await flush();
  return screen.getByTestId("notifications-popover");
}

/** Opens the "More actions" menu of the sidebar footer. */
export async function openFooterMenu(): Promise<HTMLElement> {
  fireEvent.click(screen.getByTestId("footer-more"));
  await flush();
  return screen.getByTestId("footer-menu");
}

/** Chooses an entry of the "More actions" menu. */
export async function chooseInFooterMenu(name: string): Promise<void> {
  const menu = await openFooterMenu();
  fireEvent.click(within(menu).getByRole("menuitem", { name }));
  await flush();
}

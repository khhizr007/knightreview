import { cleanup, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { PLAY_URL } from "../lib/repo";
import { LandingInfo } from "./LandingInfo";
import { GetTheApp, SiteFooter } from "./SiteChrome";

afterEach(cleanup);

describe("the Android app on the website", () => {
  it("has its own section with a Google Play badge", () => {
    render(<LandingInfo />);
    const section = screen.getByRole("region", { name: "Review your games on your phone" });
    expect(section.id).toBe("app");
    const badge = within(section).getByRole("link", { name: "Get it on Google Play" });
    expect(badge.getAttribute("href")).toBe(PLAY_URL);
    expect(within(section).getByRole("img", { name: /KnightReview app on a phone/ })).toBeTruthy();
  });

  it("is in the questions", () => {
    render(<LandingInfo />);
    expect(screen.getByText("Is there a mobile app?")).toBeTruthy();
  });

  it("takes a desktop visitor from the top bar to the app section", () => {
    render(<GetTheApp />);
    expect(screen.getByRole("link", { name: "Get the app" }).getAttribute("href")).toBe("#app");
  });

  it("is linked from the footer", () => {
    render(<SiteFooter />);
    expect(screen.getByRole("link", { name: "Android app" }).getAttribute("href")).toBe(PLAY_URL);
  });
});

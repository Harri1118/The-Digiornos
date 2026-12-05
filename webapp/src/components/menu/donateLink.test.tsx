import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import DonateLink from "./donateLink";
import { DONATE_URL } from "@/online/config";

test("the donation link renders with its label, the configured URL and a safe new tab", () => {
    const html = renderToStaticMarkup(<DonateLink />);
    expect(html).toContain("Help a wiseguy out");
    expect(html).toContain(`href="${DONATE_URL}"`);
    expect(html).toContain('target="_blank"');
    expect(html).toContain('rel="noopener noreferrer"');
});

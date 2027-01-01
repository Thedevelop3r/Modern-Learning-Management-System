import { describe, expect, it } from "vitest";
import { buildTheme } from "./theme";
import { rtlStylisPlugin } from "./rtlPlugin";

type StylisElement = Parameters<typeof rtlStylisPlugin>[0];

describe("RTL theme and stylis plugin", () => {
  it("sets MUI theme direction to rtl when requested", () => {
    expect(buildTheme("dark", "ltr").direction).toBe("ltr");
    expect(buildTheme("dark", "rtl").direction).toBe("rtl");
    expect(buildTheme("light", "rtl").direction).toBe("rtl");
  });

  it("mirrors physical left/right declarations", () => {
    const marginDecl = {
      type: "decl",
      props: "margin-left",
      children: "16px",
      value: "margin-left:16px;",
    } as unknown as StylisElement;
    rtlStylisPlugin(marginDecl, 0, [], () => "");
    expect(marginDecl.props).toBe("margin-right");
    expect(marginDecl.value).toBe("margin-right:16px;");

    const alignDecl = {
      type: "decl",
      props: "text-align",
      children: "left",
      value: "text-align:left;",
    } as unknown as StylisElement;
    rtlStylisPlugin(alignDecl, 0, [], () => "");
    expect(alignDecl.children).toBe("right");
    expect(alignDecl.value).toBe("text-align:right;");
  });
});

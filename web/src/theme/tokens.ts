/**
 * Design tokens for the Modern LMS web app.
 *
 * `brand` is decorative UI chrome (buttons, nav, glows) — free to express
 * the "techy" identity however looks good. `viz` is data-encoding color: a
 * palette checked for colour-blind safety and contrast, so change it only
 * together with a fresh contrast check.
 */

export const brand = {
  gradient: "linear-gradient(135deg, #6366F1 0%, #8B5CF6 50%, #22D3EE 100%)",
  gradientSoft: "linear-gradient(135deg, #6366F1 0%, #22D3EE 100%)",
  indigo: "#6366F1",
  violet: "#8B5CF6",
  cyan: "#22D3EE",
};

export const surface = {
  dark: {
    page: "#0a0b10",
    raised: "#11131c",
    glass: "rgba(255,255,255,0.045)",
    glassBorder: "rgba(255,255,255,0.08)",
    glassHighlight: "rgba(255,255,255,0.12)",
  },
  light: {
    page: "#f6f7fb",
    raised: "#ffffff",
    glass: "rgba(255,255,255,0.72)",
    glassBorder: "rgba(15,23,42,0.08)",
    glassHighlight: "rgba(15,23,42,0.04)",
  },
};

/** Colour-blind-safe, contrast-checked data palette. */
export const viz = {
  categorical: {
    light: [
      "#2a78d6",
      "#eb6834",
      "#1baf7a",
      "#eda100",
      "#e87ba4",
      "#008300",
      "#6250d6",
      "#e34948",
    ],
    dark: [
      "#3987e5",
      "#d95926",
      "#199e70",
      "#c98500",
      "#d55181",
      "#008300",
      "#9085e9",
      "#e66767",
    ],
  },
  status: {
    good: "#0ca30c",
    warning: "#fab219",
    serious: "#ec835a",
    critical: "#d03b3b",
  },
  ink: {
    primary: { light: "#0b0b0b", dark: "#f0efec" },
    secondary: { light: "#52514e", dark: "#c3c2b7" },
    muted: "#898781",
  },
  chartSurface: { light: "#fcfcfb", dark: "#1a1a19" },
};

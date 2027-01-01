import { createTheme, type ThemeOptions } from "@mui/material/styles";
import { brand, surface } from "./tokens";

const shared: ThemeOptions = {
  shape: { borderRadius: 14 },
  typography: {
    fontFamily: "system-ui, -apple-system, sans-serif",
    h1: { fontWeight: 700, letterSpacing: "-0.03em" },
    h2: { fontWeight: 700, letterSpacing: "-0.02em" },
    h3: { fontWeight: 700, letterSpacing: "-0.02em" },
    h4: { fontWeight: 700, letterSpacing: "-0.01em" },
    h5: { fontWeight: 600 },
    h6: { fontWeight: 600 },
    button: { fontWeight: 600, textTransform: "none" },
  },
  components: {
    MuiButton: {
      styleOverrides: {
        root: { borderRadius: 10, paddingInline: 18, paddingBlock: 9 },
      },
    },
    MuiPaper: {
      styleOverrides: {
        root: { backgroundImage: "none" },
      },
    },
    MuiAppBar: {
      styleOverrides: {
        root: { backgroundImage: "none" },
      },
    },
  },
};

export function buildTheme(mode: "dark" | "light", direction: "ltr" | "rtl" = "ltr") {
  const s = mode === "dark" ? surface.dark : surface.light;
  const isLight = mode === "light";
  return createTheme({
    ...shared,
    direction,
    palette: {
      mode,
      primary: isLight
        ? { main: "#4F46E5", light: "#6366F1", dark: "#3730A3" }
        : { main: brand.indigo, light: "#818CF8", dark: "#4338CA" },
      secondary: isLight
        ? { main: "#0E7490", light: "#0891B2", dark: "#155E75" }
        : { main: brand.cyan, dark: "#0EA5C9" },
      background: {
        default: s.page,
        paper: s.raised,
      },
      divider: s.glassBorder,
      ...(mode === "dark"
        ? {
            text: { primary: "#F1F2F6", secondary: "#9AA0B4" },
          }
        : {
            text: { primary: "#0F172A", secondary: "#475569" },
          }),
    },
  });
}

import type { StylisPlugin } from "@emotion/cache";

const PROP_FLIPS: Record<string, string> = {
  left: "right",
  right: "left",
  "margin-left": "margin-right",
  "margin-right": "margin-left",
  "padding-left": "padding-right",
  "padding-right": "padding-left",
  "border-left": "border-right",
  "border-right": "border-left",
  "border-left-width": "border-right-width",
  "border-right-width": "border-left-width",
  "border-left-color": "border-right-color",
  "border-right-color": "border-left-color",
  "border-left-style": "border-right-style",
  "border-right-style": "border-left-style",
  "border-top-left-radius": "border-top-right-radius",
  "border-top-right-radius": "border-top-left-radius",
  "border-bottom-left-radius": "border-bottom-right-radius",
  "border-bottom-right-radius": "border-bottom-left-radius",
};

/**
 * Lightweight Emotion stylis plugin that mirrors physical left/right CSS
 * declarations when the UI is in right-to-left mode (Arabic, Urdu).
 */
export const rtlStylisPlugin: StylisPlugin = (element) => {
  if (element.type !== "decl" || typeof element.props !== "string") return;
  const prop = element.props;
  const flippedProp = PROP_FLIPS[prop];
  if (flippedProp) {
    element.props = flippedProp;
    if (typeof element.value === "string") {
      element.value = element.value.replace(prop, flippedProp);
    }
    return;
  }
  if ((prop === "text-align" || prop === "float" || prop === "clear") && typeof element.children === "string") {
    if (element.children === "left") {
      element.children = "right";
      element.value = `${prop}:right;`;
    } else if (element.children === "right") {
      element.children = "left";
      element.value = `${prop}:left;`;
    }
  }
};

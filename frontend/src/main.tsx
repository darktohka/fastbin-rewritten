import "@fontsource-variable/geist";
import "@fontsource-variable/geist-mono";
import { createRoot } from "react-dom/client";

import { App } from "@/app";
import "@/styles/globals.css";

const container = document.getElementById("root");

if (!container) {
  throw new Error("Root container is missing from index.html.");
}

createRoot(container).render(<App />);

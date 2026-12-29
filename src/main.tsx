import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { SubtitleOverlayApp } from "./overlay/SubtitleOverlayApp";
import "./styles/index.css";

const params = new URLSearchParams(window.location.search);
const isOverlay = params.get("window") === "overlay";
const gameId = params.get("gameId") ?? "";

if (isOverlay) {
  document.documentElement.classList.add("overlay-mode");
  document.body.classList.add("overlay-mode");
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    {isOverlay ? <SubtitleOverlayApp gameId={gameId} /> : <App />}
  </React.StrictMode>
);

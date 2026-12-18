import React from "react";
import { FlyoutView } from "./components/FlyoutView";
import { SettingsView } from "./components/SettingsView";

export const App: React.FC = () => {
  const hash = window.location.hash;
  if (hash === "#settings") {
    return <SettingsView />;
  }
  return <FlyoutView />;
};

export default App;

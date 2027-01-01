import { useEffect, useState } from "react";
import { ReportDialog } from "../debug/FeedbackWindow";

export default function MenuReport() {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const toggle = () => setOpen((prev) => !prev);
    window.addEventListener("toggle-feedback-window", toggle);
    return () => window.removeEventListener("toggle-feedback-window", toggle);
  }, []);
  return open ? <ReportDialog gameState={null} onClose={() => setOpen(false)} /> : null;
}

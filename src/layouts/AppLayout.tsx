import { AnimatePresence, motion } from "framer-motion";
import type { ReactNode } from "react";
import { Dialogs } from "../components/Dialogs";
import { Sidebar } from "../components/Sidebar";
import { Toasts } from "../components/Toasts";
import { useStore } from "../store";

export function AppLayout({ children }: { children: ReactNode }) {
  const page = useStore((s) => s.page);
  return (
    <div className="flex h-full">
      <Sidebar />
      <main className="min-w-0 flex-1 overflow-y-auto">
        <AnimatePresence mode="wait">
          <motion.div
            key={page}
            className="mx-auto max-w-5xl px-8 py-8"
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.14 }}
          >
            {children}
          </motion.div>
        </AnimatePresence>
      </main>
      <Dialogs />
      <Toasts />
    </div>
  );
}

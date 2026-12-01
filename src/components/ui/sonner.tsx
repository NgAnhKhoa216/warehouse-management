import { Toaster as Sonner, type ToasterProps } from "sonner"

import { useTheme } from "@/stores/theme"

const Toaster = (props: ToasterProps) => {
  const theme = useTheme((s) => s.resolved)
  return (
    <Sonner
      theme={theme}
      className="toaster group"
      richColors
      closeButton
      style={
        {
          "--normal-bg": "var(--popover)",
          "--normal-text": "var(--popover-foreground)",
          "--normal-border": "var(--border)",
        } as React.CSSProperties
      }
      {...props}
    />
  )
}

export { Toaster }

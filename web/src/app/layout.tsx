import type { Metadata } from "next";
import "./globals.css";
import ThemeRegistry from "@/theme/ThemeRegistry";
import { I18nProvider } from "@/lib/i18n";
import QueryProvider from "@/lib/QueryProvider";
import { AuthProvider } from "@/lib/auth/AuthContext";
import { PlatformAuthProvider } from "@/lib/auth/PlatformAuthContext";
import { ToastProvider } from "@/lib/toast/ToastContext";

export const metadata: Metadata = {
  title: {
    default: "Modern LMS",
    template: "%s · Modern LMS",
  },
  description: "Provisioning, organization, student and staff consoles for Modern LMS.",
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" suppressHydrationWarning>
      <body>
        <I18nProvider>
          <ThemeRegistry>
            <QueryProvider>
              <ToastProvider>
                <AuthProvider>
                  <PlatformAuthProvider>{children}</PlatformAuthProvider>
                </AuthProvider>
              </ToastProvider>
            </QueryProvider>
          </ThemeRegistry>
        </I18nProvider>
      </body>
    </html>
  );
}

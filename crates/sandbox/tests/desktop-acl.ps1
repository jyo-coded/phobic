# Prints the access lists of the interactive window station and desktop. READ ONLY: it never changes them.
# Used to check that running sandboxed commands leaves them exactly as they were.
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class DesktopAcl {
  [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern IntPtr OpenWindowStation(string n, bool inherit, uint access);
  [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern IntPtr OpenDesktop(string n, uint f, bool inherit, uint access);
  [DllImport("user32.dll", SetLastError=true)] static extern bool GetUserObjectSecurity(IntPtr h, ref uint info, byte[] sd, uint len, out uint need);
  [DllImport("advapi32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern bool ConvertSecurityDescriptorToStringSecurityDescriptor(byte[] sd, uint rev, uint info, out IntPtr text, out uint len);
  static string Dump(IntPtr h) {
    if (h == IntPtr.Zero) return "cannot open: " + Marshal.GetLastWin32Error();
    uint info = 4, need; GetUserObjectSecurity(h, ref info, null, 0, out need);
    var sd = new byte[need]; if (!GetUserObjectSecurity(h, ref info, sd, need, out need)) return "cannot read: " + Marshal.GetLastWin32Error();
    IntPtr t; uint l; ConvertSecurityDescriptorToStringSecurityDescriptor(sd, 1, 4, out t, out l); return Marshal.PtrToStringUni(t);
  }
  public static string Station() { return Dump(OpenWindowStation("WinSta0", false, 0x20000)); }
  public static string Desk() { return Dump(OpenDesktop("Default", 0, false, 0x20000)); }
}
"@
"station " + [DesktopAcl]::Station()
"desktop " + [DesktopAcl]::Desk()

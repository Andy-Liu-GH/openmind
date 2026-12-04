# 给 IExpress 自解压安装包换图标。
#
# IExpress 生成的 setup.exe 带的是它自己的「光盘+软件盒」默认图标，
# 双击时用户看到的就是那个图标，和 om-app.exe 上的品牌图标不一致。
# 这里直接改 exe 的资源段：删掉 stub 原有的 RT_GROUP_ICON / RT_ICON，
# 再把 app\assets\OpenMind.ico 里的全部尺寸写进去。
#
# 用法：powershell -NoProfile -ExecutionPolicy Bypass -File installer\set-exe-icon.ps1 -Exe <setup.exe> -Ico app\assets\OpenMind.ico

param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [string]$Ico = ""
)

$ErrorActionPreference = "Stop"
if (-not $Ico) { $Ico = Join-Path (Split-Path -Parent $PSScriptRoot) "app\assets\OpenMind.ico" }
Add-Type -AssemblyName System.Drawing

Add-Type @'
using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;

public class OpenMindIconRes
{
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr BeginUpdateResourceW(string fileName, bool deleteExisting);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool UpdateResourceW(IntPtr hUpdate, IntPtr type, IntPtr name, ushort language, byte[] data, uint size);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool EndUpdateResourceW(IntPtr hUpdate, bool discard);
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr LoadLibraryExW(string file, IntPtr reserved, uint flags);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool FreeLibrary(IntPtr module);

    delegate bool NameProc(IntPtr module, IntPtr type, IntPtr name, IntPtr context);
    delegate bool LangProc(IntPtr module, IntPtr type, IntPtr name, ushort language, IntPtr context);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool EnumResourceNamesW(IntPtr module, IntPtr type, NameProc callback, IntPtr context);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool EnumResourceLanguagesW(IntPtr module, IntPtr type, IntPtr name, LangProc callback, IntPtr context);

    const int RT_ICON = 3;
    const int RT_GROUP_ICON = 14;

    /// 读出 .ico 里每一张图的原始字节与目录项。返回 (目录项, 图像字节)。
    static List<KeyValuePair<byte[], byte[]>> ReadIco(string path)
    {
        byte[] bytes = File.ReadAllBytes(path);
        if (BitConverter.ToUInt16(bytes, 0) != 0 || BitConverter.ToUInt16(bytes, 2) != 1)
            throw new InvalidDataException("not an ICO file: " + path);
        int count = BitConverter.ToUInt16(bytes, 4);
        var images = new List<KeyValuePair<byte[], byte[]>>();
        for (int i = 0; i < count; i++)
        {
            int entry = 6 + i * 16;
            int length = BitConverter.ToInt32(bytes, entry + 8);
            int offset = BitConverter.ToInt32(bytes, entry + 12);
            byte[] entryBytes = new byte[16];
            Array.Copy(bytes, entry, entryBytes, 0, 16);
            byte[] image = new byte[length];
            Array.Copy(bytes, offset, image, 0, length);
            images.Add(new KeyValuePair<byte[], byte[]>(entryBytes, image));
        }
        return images;
    }

    static List<long> ResourceNames(IntPtr module, int type)
    {
        var names = new List<long>();
        var callback = new NameProc((m, t, n, c) => { names.Add(n.ToInt64()); return true; });
        EnumResourceNamesW(module, (IntPtr)type, callback, IntPtr.Zero);
        return names;
    }

    static List<ushort> ResourceLanguages(IntPtr module, int type, long name)
    {
        var languages = new List<ushort>();
        var callback = new LangProc((m, t, n, l, c) => { languages.Add(l); return true; });
        EnumResourceLanguagesW(module, (IntPtr)type, (IntPtr)name, callback, IntPtr.Zero);
        return languages;
    }

    public static string Replace(string exePath, string icoPath)
    {
        var images = ReadIco(icoPath);

        IntPtr module = LoadLibraryExW(exePath, IntPtr.Zero, 0x2);
        if (module == IntPtr.Zero) throw new InvalidOperationException("open resources failed: " + exePath);
        var oldGroups = ResourceNames(module, RT_GROUP_ICON);
        var oldIcons = ResourceNames(module, RT_ICON);
        var groupLangs = new List<ushort>();
        foreach (long name in oldGroups)
            foreach (ushort lang in ResourceLanguages(module, RT_GROUP_ICON, name))
                if (!groupLangs.Contains(lang)) groupLangs.Add(lang);
        var iconLangs = new List<ushort>();
        foreach (long name in oldIcons)
            foreach (ushort lang in ResourceLanguages(module, RT_ICON, name))
                if (!iconLangs.Contains(lang)) iconLangs.Add(lang);
        FreeLibrary(module);
        if (groupLangs.Count == 0) groupLangs.Add(1033);
        if (iconLangs.Count == 0) iconLangs.Add(1033);

        // 组编号沿用 stub 原来的（IExpress 用 3000），没有就退回 1
        long groupId = oldGroups.Count > 0 ? oldGroups[0] : 1;

        IntPtr update = BeginUpdateResourceW(exePath, false);
        if (update == IntPtr.Zero) throw new InvalidOperationException("cannot open exe for update (maybe running): " + exePath);

        // 旧的图标与图标组整组删掉：UpdateResource 传空数据即为删除
        foreach (ushort lang in groupLangs)
            foreach (long name in oldGroups)
                UpdateResourceW(update, (IntPtr)RT_GROUP_ICON, (IntPtr)name, lang, null, 0);
        foreach (ushort lang in iconLangs)
            foreach (long name in oldIcons)
                UpdateResourceW(update, (IntPtr)RT_ICON, (IntPtr)name, lang, null, 0);

        // 新图标：每个尺寸一条 RT_ICON，编号从 1 开始
        for (int i = 0; i < images.Count; i++)
        {
            byte[] image = images[i].Value;
            if (!UpdateResourceW(update, (IntPtr)RT_ICON, (IntPtr)(i + 1), iconLangs[0], image, (uint)image.Length))
            {
                EndUpdateResourceW(update, true);
                throw new InvalidOperationException("write icon resource failed: " + Marshal.GetLastWin32Error());
            }
        }

        // 组目录：GRPICONDIR 头 + 每张图 14 字节（最后两字节是 RT_ICON 编号）
        int groupSize = 6 + images.Count * 14;
        byte[] group = new byte[groupSize];
        BitConverter.GetBytes((ushort)0).CopyTo(group, 0);
        BitConverter.GetBytes((ushort)1).CopyTo(group, 2);
        BitConverter.GetBytes((ushort)images.Count).CopyTo(group, 4);
        for (int i = 0; i < images.Count; i++)
        {
            byte[] entry = images[i].Key;
            int at = 6 + i * 14;
            Array.Copy(entry, 0, group, at, 12);          // 宽高/色数/位深/字节数
            BitConverter.GetBytes((ushort)(i + 1)).CopyTo(group, at + 12);
        }
        if (!UpdateResourceW(update, (IntPtr)RT_GROUP_ICON, (IntPtr)groupId, groupLangs[0], group, (uint)groupSize))
        {
            EndUpdateResourceW(update, true);
            throw new InvalidOperationException("write icon group failed: " + Marshal.GetLastWin32Error());
        }

        if (!EndUpdateResourceW(update, false))
            throw new InvalidOperationException("commit resource failed: " + Marshal.GetLastWin32Error());
        return "icons written: " + images.Count + " sizes, group " + groupId;
    }
}
'@

$message = [OpenMindIconRes]::Replace((Resolve-Path $Exe).Path, (Resolve-Path $Ico).Path)
Write-Output $message

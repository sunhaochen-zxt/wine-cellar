// SPDX-License-Identifier: GPL-3.0-only
// Read-only Windows icon extraction. Only standard ICO/PE icon resources
// are interpreted; the executable is never loaded, mapped or run.
import 'dart:io';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';

import 'cellar_icons.dart';
import 'cellar_theme.dart';

const _maxIconBytes = 2 * 1024 * 1024;
const _pngMagic = [137, 80, 78, 71, 13, 10, 26, 10];

int _u16(Uint8List b, int at) =>
    ByteData.sublistView(b).getUint16(at, Endian.little);
int _u32(Uint8List b, int at) =>
    ByteData.sublistView(b).getUint32(at, Endian.little);
int _i32(Uint8List b, int at) =>
    ByteData.sublistView(b).getInt32(at, Endian.little);
bool _fits(int at, int n, int size) =>
    at >= 0 && n >= 0 && at <= size && n <= size - at;

class _IconFile {
  _IconFile(this.file) : length = file.lengthSync();
  final RandomAccessFile file;
  final int length;
  int _budget = 12 * 1024 * 1024;
  Uint8List read(int at, int size) {
    if (!_fits(at, size, length) || size > _maxIconBytes || size > _budget) {
      throw const FormatException('Icon resource bounds');
    }
    _budget -= size;
    file.setPositionSync(at);
    final b = file.readSync(size);
    if (b.length != size) {
      throw const FormatException('Icon resource truncated');
    }
    return b;
  }
}

class _IconEntry {
  const _IconEntry(
    this.width,
    this.height,
    this.depth,
    this.bytes,
    this.location,
  );
  final int width, height, depth, bytes, location;
  // Prefer a useful high-resolution icon for both ordinary and HiDPI views,
  // with depth as the secondary sort. Never decode more than 256x256.
  int get rank => (width * height * 64) + depth.clamp(0, 32);
}

List<_IconEntry> _entries(Uint8List b, {required bool group}) {
  if (_u16(b, 0) != 0 || _u16(b, 2) != 1) {
    throw const FormatException('Not an icon directory');
  }
  final count = _u16(b, 4);
  final stride = group ? 14 : 16;
  if (count == 0 || count > 256 || !_fits(6, stride * count, b.length)) {
    throw const FormatException('Icon directory size');
  }
  final entries = <_IconEntry>[];
  for (var i = 0; i < count; i++) {
    final at = 6 + i * stride;
    final n = _u32(b, at + 8);
    if (n < 16 || n > _maxIconBytes) continue;
    entries.add(
      _IconEntry(
        b[at] == 0 ? 256 : b[at],
        b[at + 1] == 0 ? 256 : b[at + 1],
        _u16(b, at + 6),
        n,
        group ? _u16(b, at + 12) : _u32(b, at + 12),
      ),
    );
  }
  entries.sort((a, b) => b.rank.compareTo(a.rank));
  return entries;
}

class _Section {
  const _Section(this.rva, this.rawOffset, this.rawSize);
  final int rva, rawOffset, rawSize;
}

class _ResourceEntry {
  const _ResourceEntry(this.name, this.offset);
  final int name, offset;
  int? get id => (name & 0x80000000) == 0 ? name : null;
  bool get directory => (offset & 0x80000000) != 0;
  int get address => offset & 0x7fffffff;
}

class _PeIcons {
  _PeIcons(this.file) {
    final dos = file.read(0, 64);
    if (dos[0] != 0x4d || dos[1] != 0x5a) {
      throw const FormatException('Not a PE file');
    }
    final pe = _u32(dos, 60);
    final coff = file.read(pe, 24);
    if (_u32(coff, 0) != 0x4550) {
      throw const FormatException('Not a PE signature');
    }
    final count = _u16(coff, 6), optionalSize = _u16(coff, 20);
    if (count == 0 || count > 96 || optionalSize > 4096) {
      throw const FormatException('PE header limits');
    }
    final optional = file.read(pe + 24, optionalSize);
    final directories = switch (_u16(optional, 0)) {
      0x10b => 96,
      0x20b => 112,
      _ => throw const FormatException('Unknown PE type'),
    };
    if (!_fits(directories, 24, optional.length) ||
        _u32(optional, directories - 4) < 3) {
      throw const FormatException('No PE resource directory');
    }
    _resourceRva = _u32(optional, directories + 16);
    _resourceSize = _u32(optional, directories + 20);
    if (_resourceRva == 0 || _resourceSize < 16) {
      throw const FormatException('No PE resources');
    }
    final sections = file.read(pe + 24 + optionalSize, count * 40);
    for (var i = 0; i < count; i++) {
      final p = i * 40;
      _sections.add(
        _Section(
          _u32(sections, p + 12),
          _u32(sections, p + 20),
          _u32(sections, p + 16),
        ),
      );
    }
  }

  final _IconFile file;
  late final int _resourceRva, _resourceSize;
  final _sections = <_Section>[];

  Uint8List _rva(int rva, int size) {
    for (final section in _sections) {
      final delta = rva - section.rva;
      if (_fits(delta, size, section.rawSize)) {
        return file.read(section.rawOffset + delta, size);
      }
    }
    throw const FormatException('PE resource RVA outside file-backed sections');
  }

  Uint8List _resource(int offset, int size) {
    if (!_fits(offset, size, _resourceSize)) {
      throw const FormatException('Resource directory bounds');
    }
    return _rva(_resourceRva + offset, size);
  }

  List<_ResourceEntry> _directory(int offset) {
    final header = _resource(offset, 16);
    final n = _u16(header, 12) + _u16(header, 14);
    if (n > 4096) throw const FormatException('Too many PE resource entries');
    final bytes = _resource(offset + 16, n * 8);
    return [
      for (var i = 0; i < n; i++)
        _ResourceEntry(_u32(bytes, i * 8), _u32(bytes, i * 8 + 4)),
    ];
  }

  _ResourceEntry? _type(int id) =>
      _directory(0).where((e) => e.id == id && e.directory).firstOrNull;

  // PE icon tree is type -> group/icon -> language -> data.
  (Uint8List, int?)? _data(_ResourceEntry name, {int? language}) {
    if (!name.directory) return null;
    final languages = _directory(name.address)
        .where((e) => !e.directory)
        .toList();
    if (languages.isEmpty) return null;
    final entry =
        languages.where((e) => e.id == language).firstOrNull ?? languages.first;
    final data = _resource(entry.address, 16);
    final size = _u32(data, 4);
    if (size == 0 || size > _maxIconBytes) return null;
    return (_rva(_u32(data, 0), size), entry.id);
  }

  Uint8List? extract(int index) {
    final groups = _type(14), icons = _type(3);
    if (groups == null || icons == null) return null;
    final groupNames = _directory(groups.address)
        .where((e) => e.directory)
        .toList();
    final group = index < 0
        ? groupNames.where((e) => e.id == -index).firstOrNull
        : (index < groupNames.length ? groupNames[index] : null);
    if (group == null) return null;
    final data = _data(group);
    if (data == null) return null;
    final names = _directory(icons.address);
    for (final icon in _entries(data.$1, group: true).take(8)) {
      try {
        final name = names.where((n) => n.id == icon.location).firstOrNull;
        if (name == null) continue;
        final payload = _data(name, language: data.$2);
        if (payload == null || payload.$1.length != icon.bytes) continue;
        final decoded = _asPng(payload.$1, icon);
        if (decoded != null) return decoded;
      } on FormatException {
        // Try the next resource in this icon group, not an unrelated group.
      } on RangeError {
        // Corrupt resource.
      }
    }
    return null;
  }
}

Uint8List? _ico(_IconFile file, int index) {
  if (index != 0) return null;
  final header = file.read(0, 6);
  final count = _u16(header, 4);
  if (count == 0 || count > 256) return null;
  for (final entry in _entries(
    file.read(0, 6 + 16 * count),
    group: false,
  ).take(8)) {
    try {
      final image = _asPng(file.read(entry.location, entry.bytes), entry);
      if (image != null) return image;
    } on FormatException {
      // Try the next image.
    } on RangeError {
      // Corrupt image.
    }
  }
  return null;
}

Uint8List? _asPng(Uint8List src, _IconEntry entry) {
  if (src.length >= 33 &&
      List.generate(
        8,
        (i) => src[i],
      ).indexed.every((p) => p.$2 == _pngMagic[p.$1])) {
    final header = ByteData.sublistView(src);
    if (header.getUint32(8) != 13 ||
        header.getUint32(12) != 0x49484452 ||
        header.getUint32(16) != entry.width ||
        header.getUint32(20) != entry.height) {
      return null;
    }
    // Strip ancillary text/color-profile/animation data before handing an
    // untrusted PNG to the decoder. The output is one bounded static image.
    final png = BytesBuilder(copy: false)..add(_pngMagic);
    var at = 8, chunks = 0;
    var sawHeader = false, sawData = false;
    while (_fits(at, 12, src.length) && chunks++ < 1024) {
      final n = header.getUint32(at);
      if (!_fits(at + 12, n, src.length)) return null;
      final type = header.getUint32(at + 4);
      if (type == 0x49484452) {
        if (sawHeader || at != 8) return null;
        sawHeader = true;
      }
      if (type == 0x49444154) sawData = true;
      if (type == 0x49454e44) {
        if (n != 0 || !sawHeader || !sawData) return null;
        png.add(Uint8List.sublistView(src, at, at + 12));
        return png.takeBytes();
      }
      if ([0x49484452, 0x504c5445, 0x49444154, 0x74524e53].contains(type)) {
        // Validate retained chunks before copying.
        if (_crc32(Uint8List.sublistView(src, at + 4, at + 8 + n)) !=
            header.getUint32(at + 8 + n)) {
          return null;
        }
        png.add(Uint8List.sublistView(src, at, at + 12 + n));
      } else if ((src[at + 4] & 0x20) == 0) {
        // Unknown critical chunk.
        return null;
      }
      at += n + 12;
    }
    return null;
  }
  // Standard uncompressed Windows BITMAPINFOHEADER icons. Unsupported
  // compressed/bitfield formats gracefully fall back to the generic icon.
  if (src.length < 40) return null;
  final header = _u32(src, 0);
  final w = _i32(src, 4), h = _i32(src, 8), bits = _u16(src, 14);
  if (header != 40 ||
      w != entry.width ||
      h.abs() != 2 * entry.height ||
      _u16(src, 12) != 1 ||
      _u32(src, 16) != 0 ||
      ![1, 4, 8, 24, 32].contains(bits)) {
    return null;
  }
  final height = entry.height;
  final paletteCount = bits <= 8
      ? (_u32(src, 32) == 0 ? 1 << bits : _u32(src, 32))
      : 0;
  if (bits <= 8 && paletteCount > 1 << bits) return null;
  final start = 40 + paletteCount * 4;
  final xorStride = ((w * bits + 31) ~/ 32) * 4;
  final maskStride = ((w + 31) ~/ 32) * 4;
  final mask = start + xorStride * height;
  if (!_fits(start, xorStride * height, src.length)) return null;
  final hasMask = _fits(mask, maskStride * height, src.length);
  if (!hasMask && bits != 32) return null;
  final hasAlpha =
      bits == 32 &&
      List.generate(height, (y) => y).any(
        (y) => List.generate(
          w,
          (x) => src[start + y * xorStride + x * 4 + 3],
        ).any((a) => a != 0),
      );
  final rgba = Uint8List(w * height * 4);
  for (var y = 0; y < height; y++) {
    final sy = h > 0 ? height - 1 - y : y;
    final row = start + sy * xorStride;
    for (var x = 0; x < w; x++) {
      final dst = (y * w + x) * 4;
      int p;
      if (bits >= 24) {
        p = row + x * (bits ~/ 8);
      } else {
        final index = switch (bits) {
          8 => src[row + x],
          4 => (src[row + x ~/ 2] >> ((1 - x % 2) * 4)) & 15,
          _ => (src[row + x ~/ 8] >> (7 - x % 8)) & 1,
        };
        if (index >= paletteCount) return null;
        p = 40 + index * 4;
      }
      rgba[dst] = src[p + 2];
      rgba[dst + 1] = src[p + 1];
      rgba[dst + 2] = src[p];
      final transparent =
          hasMask &&
          (src[mask + sy * maskStride + x ~/ 8] & (1 << (7 - x % 8))) != 0;
      rgba[dst + 3] = hasAlpha ? src[p + 3] : (transparent ? 0 : 255);
    }
  }
  return _encodePng(w, height, rgba);
}

Uint8List _be32(int n) {
  final b = ByteData(4)..setUint32(0, n);
  return b.buffer.asUint8List();
}

int _crc32(Uint8List bytes) {
  var crc = 0xffffffff;
  for (final b in bytes) {
    crc ^= b;
    for (var i = 0; i < 8; i++) {
      crc = (crc >> 1) ^ ((crc & 1) == 1 ? 0xedb88320 : 0);
    }
  }
  return crc ^ 0xffffffff;
}

Uint8List _encodePng(int w, int h, Uint8List rgba) {
  final image = BytesBuilder(copy: false)..add(_pngMagic);
  void chunk(String name, List<int> data) {
    final body = Uint8List.fromList([...name.codeUnits, ...data]);
    image
      ..add(_be32(data.length))
      ..add(body)
      ..add(_be32(_crc32(body)));
  }

  chunk('IHDR', [..._be32(w), ..._be32(h), 8, 6, 0, 0, 0]);
  final rows = BytesBuilder(copy: false);
  for (var y = 0; y < h; y++) {
    rows
      ..addByte(0)
      ..add(Uint8List.sublistView(rgba, y * w * 4, (y + 1) * w * 4));
  }
  chunk('IDAT', zlib.encode(rows.takeBytes()));
  chunk('IEND', []);
  return image.takeBytes();
}

/// Extract a locally stored icon; does not use a shell, launch Wine, or
/// modify the file. File-system and parse failures yield the generic fallback.
Uint8List? extractWindowsIcon(String path, {int index = 0}) {
  final suffix = path.toLowerCase();
  if (!path.startsWith('/') ||
      !['.exe', '.dll', '.ico'].any(suffix.endsWith) ||
      index < -65535 ||
      index > 4095) {
    return null;
  }
  RandomAccessFile? file;
  try {
    if (FileStat.statSync(path).type != FileSystemEntityType.file) return null;
    file = File(path).openSync();
    final reader = _IconFile(file);
    return suffix.endsWith('.ico')
        ? _ico(reader, index)
        : _PeIcons(reader).extract(index);
  } on FileSystemException {
    return null;
  } on FormatException {
    return null;
  } on RangeError {
    return null;
  } finally {
    file?.closeSync();
  }
}

class _ProgramIconCache {
  final _cache = <(String, int, int, int), Future<Uint8List?>>{};
  Future<void> _queue = Future.value();
  int _pending = 0;

  Future<Uint8List?> _one(String path, int index) async {
    if (!path.startsWith('/') ||
        !['.exe', '.dll', '.ico'].any(path.toLowerCase().endsWith)) {
      return null;
    }
    final stat = await FileStat.stat(path);
    if (stat.type != FileSystemEntityType.file) return null;
    final key = (path, index, stat.size, stat.modified.microsecondsSinceEpoch);
    final previous = _cache.remove(key);
    if (previous != null) {
      _cache[key] = previous;
      return previous;
    }
    if (_pending >= 64) return null;
    _pending++;
    final future = _queue
        .then((_) => Isolate.run(() => extractWindowsIcon(path, index: index)))
        .whenComplete(() => _pending--);
    _queue = future.then<void>((_) {}, onError: (Object e, StackTrace s) {});
    _cache[key] = future;
    while (_cache.length > 128) {
      _cache.remove(_cache.keys.first);
    }
    return future;
  }

  Future<Uint8List?> get(String exe, String? icon, int? index) async {
    // Only real local file names parsed; an unreadable shortcut icon falls
    // back to the primary executable without affecting launch behavior.
    if (icon != null) {
      final value = await _one(icon, index ?? 0);
      if (value != null) return value;
    }
    return _one(exe, 0);
  }
}

final _icons = _ProgramIconCache();

class ProgramIcon extends StatefulWidget {
  const ProgramIcon({
    super.key,
    required this.executable,
    this.iconPath,
    this.iconIndex,
    this.revision = 0,
  });
  final String executable;
  final String? iconPath;
  final int? iconIndex;
  final int revision;
  @override
  State<ProgramIcon> createState() => _ProgramIconState();
}

class _ProgramIconState extends State<ProgramIcon> {
  late Future<Uint8List?> _future = _load();
  Future<Uint8List?> _load() => Platform.isLinux
      ? _icons.get(widget.executable, widget.iconPath, widget.iconIndex)
      : Future.value(null);

  @override
  void didUpdateWidget(ProgramIcon oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.executable != widget.executable ||
        oldWidget.iconPath != widget.iconPath ||
        oldWidget.iconIndex != widget.iconIndex ||
        oldWidget.revision != widget.revision) {
      _future = _load();
    }
  }

  @override
  Widget build(BuildContext context) => FutureBuilder<Uint8List?>(
    future: _future,
    builder: (context, snapshot) {
      const fallback = CellarIconBadge(CellarIcons.appsRounded);
      final bytes = snapshot.data;
      if (snapshot.connectionState != ConnectionState.done || bytes == null) {
        return fallback;
      }
      return SizedBox.square(
        dimension: 42,
        child: Image.memory(
          bytes,
          fit: BoxFit.contain,
          filterQuality: FilterQuality.medium,
          // Cap decoded texture size in the UI independent of file metadata.
          cacheWidth: 128,
          errorBuilder: (_, _, _) => fallback,
        ),
      );
    },
  );
}

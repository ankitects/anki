# Anki -- Mã nguồn phiên bản máy tính

[![Trạng thái
Build](https://github.com/ankitects/anki/actions/workflows/ci.yml/badge.svg)](https://github.com/ankitects/anki/actions/workflows/ci.yml)
[![Tài
liệu](https://img.shields.io/badge/docs-dev--docs.ankiweb.net-blue)](https://dev-docs.ankiweb.net/en/latest/)
[![Độ bao phủ kiểm
thử](https://sonarcloud.io/api/project_badges/measure?project=ankitects_anki&metric=coverage)](https://sonarcloud.io/summary/new_code?id=ankitects_anki)

Kho lưu trữ này chứa mã nguồn của phiên bản Anki dành cho máy tính.

**[Trang web chính thức của Anki](https://apps.ankiweb.net/)**

## Giới thiệu

Anki là một phần mềm học tập sử dụng phương pháp lặp lại ngắt quãng
(spaced repetition).

Để tìm hiểu thêm về Anki, hãy truy cập [trang web chính
thức](https://apps.ankiweb.net/).

## Bắt đầu

### Đóng góp cho dự án

Bạn muốn đóng góp cho Anki? Hãy xem [Hướng dẫn đóng
góp](https://github.com/ankitects/anki/blob/main/docs/contributing.md).

Để biết thêm thông tin về cách xây dựng và phát triển Anki từ mã nguồn,
hãy xem [Tài liệu phát
triển](https://github.com/ankitects/anki/blob/main/docs/development.md).

### Những người đóng góp

Danh sách những người đã đóng góp cho Anki được ghi trong tệp
[CONTRIBUTORS](https://github.com/ankitects/anki/blob/main/CONTRIBUTORS).

### Các bản Anki thử nghiệm (Beta)

Nếu bạn muốn trải nghiệm các bản phát triển của Anki nhưng không muốn tự
biên dịch mã nguồn, hãy xem [hướng dẫn sử dụng các bản Anki
Beta](https://docs.ankiweb.net/releases/betas/intro.html).

## Giấy phép

Giấy phép của Anki được mô tả trong tệp
[LICENSE](https://github.com/ankitects/anki/blob/main/LICENSE).

---

# Hướng dẫn cài đặt môi trường và chạy Anki từ mã nguồn trên Windows

> Hướng dẫn này dựa trên tệp hướng dẫn cài đặt được cung cấp kèm theo.
> Đây là quy trình chuẩn bị môi trường phát triển và chạy Anki từ mã
> nguồn, không phải cách cài Anki thông thường từ trang chủ.

## 1. Cài đặt Ninja

Mở **Command Prompt (CMD)** hoặc Windows Terminal và chạy:

```powershell
winget install Ninja-build.Ninja
```

## 2. Cài đặt các công cụ cần thiết

Cài đặt lần lượt các công cụ sau:

### 2.1. Git

- Tải Git từ [git-scm.com](https://git-scm.com/download/win).
- Cài đặt Git.
- Thêm đường dẫn sau vào biến môi trường hệ thống `Path`:

```text
C:\Program Files\Git\usr\bin
```

### 2.2. Rustup

- Tải Rustup từ [rustup.rs](https://rustup.rs/).
- Chạy trình cài đặt.
- Khi được hỏi lựa chọn cài đặt, chọn **1** (cài đặt mặc định).

### 2.3. Python

- Tải Python từ
  [python.org](https://www.python.org/downloads/windows/).
- Chạy trình cài đặt.
- Khi trình cài đặt hỏi xác nhận theo hướng dẫn, nhập `y`.

### 2.4. MSYS2

- Tải MSYS2 từ [msys2.org](https://www.msys2.org/) và cài đặt.
- Mở terminal MSYS2 phù hợp, chạy lệnh:

```bash
pacman -S --noconfirm rsync
```

- Thêm đường dẫn sau vào biến môi trường hệ thống `Path`:

```text
C:\msys64\usr\bin
```

### 2.5. Visual Studio -- Desktop development with C++

- Tải Visual Studio từ
  [visualstudio.microsoft.com](https://visualstudio.microsoft.com/).
- Mở **Visual Studio Installer**.
- Trong mục **Workloads**, chọn **Desktop development with C++**.
- Tiến hành cài đặt.
- Sau khi cài đặt hoàn tất, khởi động lại máy tính.

## 3. Tải mã nguồn Anki

Sau khi cài đặt đầy đủ các công cụ:

1. Mở CMD, PowerShell hoặc Windows Terminal.
2. Chuyển đến thư mục mà bạn muốn lưu dự án.
3. Clone kho mã nguồn chính thức:

```bash
git clone https://github.com/ankitects/anki.git
```

4. Mở thư mục dự án vừa tải bằng IDE. Tài liệu gốc khuyến nghị sử dụng
   Visual Studio Code.

## 4. Chạy Anki từ mã nguồn

Trong terminal của IDE, bảo đảm terminal đang ở thư mục gốc của dự án
Anki, sau đó chạy:

```powershell
.\run anki
```

Lần chạy đầu tiên có thể mất khá nhiều thời gian vì dự án cần chuẩn bị
và xây dựng các thành phần cần thiết.

Nếu cửa sổ ứng dụng Anki xuất hiện, quá trình chạy đã thành công.

## 5. Kiểm tra sau khi cài đặt

- [ ] Đã cài Ninja.
- [ ] Đã cài Git và thêm đường dẫn vào `Path`.
- [ ] Đã cài Rustup với lựa chọn 1.
- [ ] Đã cài Python.
- [ ] Đã cài MSYS2 và `rsync`.
- [ ] Đã thêm đường dẫn MSYS2 vào `Path`.
- [ ] Đã cài workload **Desktop development with C++** trong Visual
  Studio.
- [ ] Đã khởi động lại máy tính.
- [ ] Đã clone repository Anki.
- [ ] Đã mở thư mục dự án bằng IDE.
- [ ] Đã chạy `.\run anki` và thấy cửa sổ Anki.

## 6. Lưu ý

- Nếu vừa thay đổi biến môi trường `Path`, hãy đóng và mở lại terminal
  để terminal nhận cấu hình mới.
- Lệnh `.\run anki` phải được chạy tại thư mục gốc của repository
  Anki.
- Nếu lệnh không chạy, hãy kiểm tra lại các công cụ đã cài, đường dẫn
  `Path` và thông báo lỗi trong terminal.
- Quy trình này dùng để chạy Anki từ mã nguồn. Nếu mục tiêu của nhóm
  chỉ là phát triển StudyFlow dưới dạng Add-on, thông thường có thể
  phát triển trên bản Anki Desktop đã cài sẵn mà không cần tự biên
  dịch toàn bộ Anki. Hãy xác nhận yêu cầu môn học trước khi chọn quy
  trình.

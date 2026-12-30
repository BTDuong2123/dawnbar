# Cài Dawnbar cho nhiều máy

Chỉ cần một file: `dist\Dawnbar-Setup.exe`. Chép sang máy khác (USB, mạng nội bộ) và mở lên. Cần Windows 10 bản 2004 trở lên hoặc Windows 11, 64-bit. Không cần quyền quản trị.

## Cài bằng tay

Mở `Dawnbar-Setup.exe` và chọn:

- **Nhẹ**: ít hiệu ứng, ẩn ô Disk/RAM/CPU trên thanh. Chức năng vẫn đủ, bật lại được trong Settings.
- **Đầy đủ**: đủ hiệu ứng và các ô trên thanh.

Ở lần mở đầu, Dawnbar hỏi có thay taskbar, Start và Alt+Tab, hiện thông báo và tự chạy khi đăng nhập không. Chưa bật thì chưa thay gì. Muốn đổi chế độ thì mở lại file cài và chọn cái kia, các cài đặt khác được giữ nguyên.

## Mở cài đặt và tùy chỉnh

Bảng cài đặt là của Dawnbar, không nằm trong app Settings của Windows. Có hai chỗ mở:

- Danh sách ứng dụng trong Start: **Cài đặt Dawnbar** (Windows tiếng Anh ghi là **Dawnbar Settings**).
- Settings > Apps > Dawnbar > **Modify**.

Trong đó có nút đổi Nhẹ / Đầy đủ, bật tắt từng ô, màu nhấn, màu kính, màu vạch dưới ứng dụng, cỡ icon, khoảng cách giữa các icon và các ô, độ rộng tên bài hát, sóng nhạc, bóng, bo góc.

## Cài hàng loạt, không hỏi gì

```powershell
.\Dawnbar-Setup.exe --setup --silent --light
```

Đổi `--light` thành `--full` để cài chế độ Đầy đủ. Lệnh cài cho tài khoản Windows đang đăng nhập, không mở ứng dụng và không cho tự chạy. Gỡ im lặng: `--uninstall --silent` (giữ lại cài đặt).

## Cài kèm cấu hình của bạn

1. Trên máy đã chỉnh xong: Cài đặt Dawnbar > Quyền riêng tư > **Cài đặt cho máy khác** > Lưu. Giữ tên `Dawnbar-Setup.toml`.
2. Đặt file đó cạnh `Dawnbar-Setup.exe` rồi chép cả hai sang máy khác.
3. Mở bộ cài và chọn **Theo cấu hình kèm sẵn**. Cài không hỏi thì dùng:

```powershell
.\Dawnbar-Setup.exe --setup --silent --given
```

File này có màu, kích thước và các ô, nhưng không có tên, địa điểm, tài khoản, địa chỉ lịch, đường dẫn chương trình và mục đã ghim. Những thứ đó trên máy nhận được giữ nguyên.

## Tự nhẹ đi khi máy bận

Khi chơi game, dùng pin hoặc RAM từ 92% trở lên, Dawnbar tạm chạy như chế độ Nhẹ và đo thưa hơn; hết bận (RAM xuống dưới 85%) thì trở lại như cũ. Pin và RAM được xem lại mỗi phút một lần. Tắt ở Giao diện > **Tự nhẹ đi khi máy bận**.

Nhịp đo RAM/CPU/Disk (2, 5 hoặc 10 giây) nằm ở trang Tiện ích.

## Trang Tối ưu máy

Cài đặt Dawnbar > **Tối ưu máy**:

- **Chế độ tập trung**: chọn ứng dụng, bấm một lần để đóng hết, bấm lại để mở lại. Ứng dụng được đóng như khi bấm nút X, nên việc chưa lưu vẫn được hỏi. Nút này cũng có trong menu chuột phải của thanh sau khi đã chọn ít nhất một ứng dụng.
- **Nhường CPU khi chạy nền**: ứng dụng được chọn nhường CPU khi không ở phía trước. Không nên chọn ứng dụng nhạc, gọi điện hay quay màn hình.
- **Khởi động cùng Windows**: xem ứng dụng nào tự chạy; nút bên cạnh mở trang của Windows để bật tắt.
- **Dung lượng ổ đĩa**: file tạm không dùng tới từ một tuần trở lên, và Thùng rác. Chỉ xóa khi bấm và xác nhận; xóa rồi không lấy lại được.

## Gỡ, hoặc lấy lại taskbar

- Gỡ: Settings > Apps > Dawnbar > Uninstall.
- Lấy lại taskbar của Windows ngay:

```powershell
& "$env:LOCALAPPDATA\Programs\Dawnbar\dawnbar.exe" --restore
```

## Lưu ý

- File chưa ký số nên SmartScreen có thể cảnh báo ở lần mở đầu. So mã SHA-256 với `dist\SHA256SUMS.txt` để chắc là đúng file.
- Dawnbar không tự cập nhật.

## Khác gì bản gốc

Dựa trên [fursonek/smooth](https://github.com/fursonek/smooth) 0.6.1 (nhánh main), sửa ngày 29/12/2026:

- Bộ cài một file, có lựa chọn Nhẹ / Đầy đủ.
- Dọn bộ nhớ một lần sau khi khởi động; ở chế độ Nhẹ trả thêm bộ nhớ không dùng cho Windows.
- Danh sách ứng dụng to hơn (icon 32 px), ô nhạc nhỏ hơn.
- Tên, logo, thư mục dữ liệu và khóa registry riêng. Bỏ tự cập nhật.
- Hỏi từng việc ở lần mở đầu trước khi thay giao diện hay đọc thông báo.
- Không dùng hàm Windows không có trong tài liệu. Vì vậy trên Windows 10 kính lấy từ hình nền, thông báo của ứng dụng khác tới chậm hơn (tối đa khoảng một phút), hình xem trước cửa sổ có góc vuông.
- Bóng dưới các ô mờ dần, không còn là mảng đen.
- Rê chuột vào icon chỉ phóng to đúng icon đó, không còn ô trắng phía sau và các icon bên cạnh giữ nguyên cỡ.
- Hiệu ứng đã đứng yên không còn giữ CPU chạy (lỗi 60 lần mỗi giây trên Windows 10).
- Cửa sổ không còn bị đẩy lên xuống khi máy nặng và Windows trả lời chậm.
- Ẩn ghim của ứng dụng Store đã gỡ, game Steam không còn cài và các lối tắt gỡ cài đặt.
- Ô nhạc giữ nguyên bề ngang khi đổi bài.
- Mục "Cài đặt Dawnbar" trong danh sách ứng dụng, nút Modify trong Settings > Apps, và thêm tùy chỉnh về màu và kích thước.
- Start cao gần bằng màn hình, danh sách ứng dụng xếp theo chữ cái như Windows 11 (đổi ở Start và tìm kiếm).
- Trang Tối ưu máy.
- Sóng nhạc vẽ 20 lần mỗi giây thay vì 60, đỡ tốn CPU khi phát nhạc.

Giấy phép GPL-3.0: khi đưa file `.exe` cho người ngoài, phải cung cấp kèm mã nguồn của bản này và file `LICENSE`.

Build lại: chạy `build-setup.ps1`.

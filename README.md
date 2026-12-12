# Seamless Music 0.2.0 trên Botkeep

Nhánh **botkeep** chứa chương trình đã biên dịch cho Linux x86-64, glibc từ 2.34. Chọn môi trường Node.js 22 hoặc 24 để khởi động. Máy chủ chạy bằng Rust.

1. Tải nhánh `botkeep` của `DKxai/Seamless-music` vào thư mục riêng. Nếu dùng ZIP, đặt `package.json`, `start.mjs` và `seamless-music` ngay thư mục gốc của máy chủ.
2. Đặt biến môi trường trong panel hoặc sao chép `.env.example` thành `.env`. Đặt `APP_KEY` bằng khóa ngẫu nhiên riêng dài ít nhất 24 ký tự. Giữ `DATA_DIR=./data` trên ổ đĩa bền vững.
3. Để đăng nhập OAuth, đặt `PUBLIC_URL` bằng địa chỉ HTTPS của ứng dụng, điền thông tin dịch vụ và đăng ký chính xác đường dẫn `/oauth/callback` trên tên miền đó.
4. Chọn `npm start` hoặc tệp khởi động `start.mjs`. Nếu panel yêu cầu bước build, dùng `npm run build`. Trình khởi động ưu tiên `SERVER_PORT`, sau đó là `PORT` rồi đến 8080.
5. Mở `/healthz` trên địa chỉ máy chủ. Nếu thấy `ok`, mở trang chủ và nhập `APP_KEY`. Vào **Kết nối**, đăng nhập các dịch vụ, sau đó chọn **Chuyển nhạc → Tất cả → Nhập tất cả**.

Thông tin từng dịch vụ, giới hạn và khôi phục tiến độ nằm trong [START-HERE.txt](START-HERE.txt). Khi cập nhật, giữ lại `.env` và `data/`. Không đưa các tệp đó lên GitHub.

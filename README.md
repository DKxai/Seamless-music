# Seamless Music

Ứng dụng cá nhân bằng Rust để chuyển playlist, bài yêu thích và mốc nghe giữa các dịch vụ. Máy chủ nhúng giao diện web tiếng Việt và lưu tiến độ trong SQLite. Bạn có thể đóng trình duyệt sau khi hàng đợi được tạo.

## Nhập cả thư viện

1. Mở **Kết nối**, đăng nhập hoặc cấu hình token cho từng dịch vụ. Sau khi đăng nhập, chọn **Kiểm tra lại**.
2. Trong **Chuyển nhạc → Tất cả**, chọn nguồn và đích. **Bài yêu thích** được chọn sẵn.
3. Bấm **Nhập tất cả** một lần. Mở **Hoạt động** để xem tiến độ tổng, tạm dừng, tiếp tục hoặc mở từng playlist.

Máy chủ tự duyệt các trang mà tài khoản được phép đọc. Bài yêu thích được xếp hàng riêng ngay từ đầu. Một playlist lỗi không chặn các playlist còn lại. Không có giới hạn số playlist do ứng dụng đặt ra. Dung lượng ổ đĩa, quyền truy cập, kích thước playlist, hạn mức và tốc độ của từng dịch vụ vẫn áp dụng.

Mỗi playlist tạo một bản sao mới ở đích. Tên bản sao tối đa 100 ký tự. Các bài ghép chắc chắn giữ thứ tự tương đối và số lần lặp. Bài đã thích ở đích được giữ lại. Nếu ứng dụng chưa xác định được bản thu, mở **Hoạt động → Bài cần ghép**. Một lựa chọn thủ công cũng áp dụng cho cùng mã bài đang chờ trong lần nhập đó. Sau khi ghép đủ, những bài bổ sung được đưa vào cuối playlist đã chuyển. Nếu muốn duyệt mọi bài trước khi ghi hoặc giữ cả vị trí của bài chưa ghép, chọn **Playlist → Xem trước**.

Gửi lại lệnh nhập cùng chiều khi lần nhập trước chưa kết thúc sẽ mở lại lần đó. Sau khi hoàn tất, bấm nhập lại sẽ tạo bản sao mới. Để chỉ thêm bài mới, chọn **Lưu lịch** trên playlist đã chuyển đầy đủ. Các chu kỳ hỗ trợ gồm 1 giờ, 6 giờ, 1 ngày và 1 tuần. Lịch chỉ chạy khi máy chủ hoạt động. Nếu nguồn hoặc đích bị cắt bớt hoặc đổi thứ tự so với lần xác minh gần nhất, ứng dụng dừng để bạn kiểm tra. Lịch không xóa bài. Tắt lịch cũng dừng việc ghi tự động đang chờ.

## Gói Linux cho Botkeep

Trên Linux x86-64 với glibc 2.34 trở lên, chạy `sh distribution/package.sh` để tạo `target/Seamless-Music-linux-x86_64.zip`. Giải nén vào thư mục máy chủ riêng. Đặt các biến môi trường bên dưới và dùng `node start.mjs` hoặc `npm start`. Trình khởi chạy tùy chọn cho Node 22+ đọc .env nếu có, ưu tiên SERVER_PORT do panel cấp rồi mới đến PORT và khởi động tệp thực thi Rust.

## Chạy máy chủ trực tiếp

Cần Rust ổn định, trình biên dịch C cho SQLite và Cargo.lock đi kèm. Có thể biên dịch trên máy khác, sau đó chép riêng tệp thực thi tương thích sang máy chủ tài nguyên thấp.

```sh
cargo build --release --locked -j 1
export HOST=127.0.0.1 PORT=8080 DATA_DIR=./data MUSIC_MARKET=VN
# Đặt APP_KEY bằng biến môi trường riêng trước khi chạy.
./target/release/seamless-music
```

Dùng một khóa ngẫu nhiên riêng có ít nhất 24 ký tự. Có thể tạo khóa trong terminal cá nhân bằng `python3 -c "import secrets; print(secrets.token_urlsafe(32))"`. Không đưa khóa hoặc token vào Git, URL hay nhật ký máy chủ.

Trên Botkeep, dùng đúng cổng được cấp, đặt `HOST=0.0.0.0`, giữ `DATA_DIR` trên ổ đĩa bền vững và dùng HTTPS ở đầu vào. Chạy một tiến trình duy nhất cho mỗi thư mục dữ liệu. `GET /healthz` trả `ok`. Chương trình đọc biến môi trường của tiến trình và không tự nạp tệp .env.

### Kết nối

Đặt `PUBLIC_URL` là địa chỉ HTTPS của máy chủ hoặc `http://127.0.0.1:8080` khi chạy cục bộ. Đăng ký chính xác `PUBLIC_URL/oauth/callback` ở mỗi dịch vụ dùng OAuth. Cấp quyền đọc và ghi playlist, thư viện và các quyền bổ sung theo tính năng bạn dùng.

| Dịch vụ | OAuth hoặc token máy chủ | Phạm vi |
| --- | --- | --- |
| Spotify | SPOTIFY_CLIENT_ID, SPOTIFY_CLIENT_SECRET nếu có, hoặc SPOTIFY_TOKEN | Playlist mà tài khoản được phép đọc, bài đã lưu, theo dõi nghệ sĩ và điều khiển phiên phát |
| Apple Music | APPLE_DEVELOPER_TOKEN và APPLE_USER_TOKEN | Thư viện và danh mục MusicKit. Dùng mã playlist thư viện khi nhập ID đích thủ công |
| TIDAL | TIDAL_CLIENT_ID, TIDAL_CLIENT_SECRET nếu có, hoặc TIDAL_TOKEN | Playlist sở hữu và đã lưu, bộ sưu tập yêu thích. Playlist mới ở chế độ UNLISTED, người có liên kết có thể mở |
| YouTube | GOOGLE_CLIENT_ID, GOOGLE_CLIENT_SECRET hoặc GOOGLE_TOKEN | YouTube Data API v3. Bật API cho dự án Google. Dùng playlist của tài khoản, video đã thích và kênh đăng ký |
| CSV | Không cần tài khoản | Nhập nhiều tệp UTF-8, sao lưu danh sách bài, tải từng tệp từ Hoạt động |

Spotify và YouTube tạo playlist riêng tư. Một số dịch vụ giới hạn playlist của người khác, bài không có ở khu vực đã chọn hoặc siêu dữ liệu có thể đọc. Dữ liệu YouTube có thể gồm video ngoài âm nhạc và không bao gồm mọi nội dung riêng của YouTube Music. Nếu Apple không trả trạng thái yêu thích, bước đó dừng và bạn có thể chọn playlist Favorite Songs. Với nghệ sĩ, luôn duyệt thủ công.

### CSV và khôi phục

Mỗi tệp CSV tối đa 16 MiB. Cột Title hoặc Track Name là bắt buộc. Nên có Artist, Duration MS và ISRC. Dùng cột Spotify URI hoặc Track URI chứa mã dạng spotify:track:… để nhập lại đúng bài Spotify và bỏ qua bước tìm kiếm. Khi đổi dịch vụ, ứng dụng ghép theo ISRC, tên bài, phiên bản, nghệ sĩ và thời lượng. Bản ghi thiếu bằng chứng cần được duyệt.

Nếu gặp giới hạn tốc độ, máy chủ lưu tiến độ, tôn trọng Retry-After và thử lại có giới hạn. Với QUOTA_EXCEEDED của Spotify, dịch vụ dừng thao tác bị giới hạn. Chọn **Tiếp tục** sau thời gian được báo. Nếu chưa rõ một lần ghi đã thành công hay chưa, máy chủ đối chiếu lại đích. Khi kết quả tạo playlist không xác định, dùng **Gắn playlist đích** sau khi kiểm tra thư viện.

### Quyền riêng tư

Ứng dụng dùng một khóa chung cho thư viện cá nhân. Người có khóa có thể đọc dữ liệu và thực hiện thao tác với các tài khoản đã kết nối. Tệp accounts.sqlite3 chứa token không mã hóa. Giới hạn quyền truy cập thư mục dữ liệu, sao lưu cả thư mục khi máy chủ đã dừng và dùng thư mục khác nếu chuyển sang tài khoản khác. Khóa phiên chỉ xóa khóa khỏi trang hiện tại.

Ứng dụng gửi siêu dữ liệu cần thiết đến dịch vụ được chọn để tìm và ghi bài. **Nghe tiếp → Tìm bài** gửi liên kết bài đã chuẩn hóa đến Songlink theo yêu cầu. Ứng dụng không tải hoặc chuyển tệp âm thanh. Khả năng phát tiếp đúng giây phụ thuộc dịch vụ và thiết bị. Dự án Android trong app/ là ứng dụng đồng hành riêng.

## Kiểm tra

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
node --test tests/web_controls.mjs
cargo build --release --locked
python3 tests/server_smoke.py target/release/seamless-music
python3 tests/bulk_smoke.py target/release/seamless-music 125 805
```

Các bài kiểm thử Rust mô phỏng phản hồi của dịch vụ và chạy hàng đợi thật. Node kiểm tra trình xử lý sự kiện bằng phần tử giả. Hai kiểm thử Python dùng tiến trình Linux và thư mục dữ liệu tạm, không cần tài khoản. Kiểm tra trên tài khoản thật vẫn cần cho từng tổ hợp dịch vụ, thị trường và quyền OAuth.

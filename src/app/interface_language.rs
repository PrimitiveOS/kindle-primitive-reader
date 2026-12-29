//! Reader interface language, independent of book language and document text.
//!
//! Vietnamese covers fixed screen titles, reading bars, top action titles,
//! built-in bottom configuration labels, all static dispatcher choices, the selection popup and read timer. Catalan
//! covers fixed screen titles, top controls, Navigation, Search, Library actions, shared labels,
//! selection-popup actions, reading-font and CSS typography controls, main reading Style
//! and Layout controls, core bottom reading settings, and footer/status bars.
//! Arabic covers core Reader labels, all top-control and Pages-grid actions,
//! Navigation, Search, and the selection popup; unfinished UI keeps its
//! explicit English fallback. Spanish covers core screen titles, reading and
//! navigation actions, all static gesture-dispatcher choices, and selection
//! labels; other strings use English. Japanese covers common fixed reading,
//! navigation, search, library and selection labels, with English fallback.

use serde::{Deserialize, Serialize};

mod catalan;
mod japanese;
mod spanish;
mod supplement;

// Gesture labels are fixed Reader-owned strings; their numeric values remain
// unchanged. This keyed catalog keeps English search aliases stable if the
// binding list is reordered.
const VIETNAMESE_DISPATCHER_LABELS: &[(&str, &str)] = &[
    ("Default behavior", "Hành vi mặc định"),
    ("Do nothing", "Không làm gì"),
    ("Pass through", "Chuyển tiếp"),
    ("Next page", "Trang tiếp"),
    ("Previous page", "Trang trước"),
    ("Contents", "Mục lục"),
    ("Bookmarks", "Dấu trang"),
    (
        "Search bookmarks, highlights and notes",
        "Tìm dấu trang, đoạn đánh dấu và ghi chú",
    ),
    ("Page browser", "Duyệt trang"),
    ("Toggle bookmark", "Bật/tắt dấu trang"),
    ("Skim", "Đọc lướt"),
    ("Toggle page flipping", "Bật/tắt lật trang"),
    ("Toggle bookmark flipping", "Bật/tắt lật theo dấu trang"),
    ("Find in book", "Tìm trong sách"),
    (
        "Last full-text search results",
        "Kết quả tìm toàn văn gần nhất",
    ),
    ("Go to search start page", "Đến trang bắt đầu tìm kiếm"),
    ("Dictionary", "Từ điển"),
    ("Cycle through dictionary presets", "Chuyển mẫu từ điển"),
    ("Highlights", "Đoạn đánh dấu"),
    ("Book map", "Bản đồ sách"),
    ("Book map overview", "Tổng quan bản đồ sách"),
    ("Go to page", "Đến trang"),
    ("First page", "Trang đầu"),
    ("Last page", "Trang cuối"),
    ("Random page", "Trang ngẫu nhiên"),
    ("Pin current page", "Ghim trang hiện tại"),
    ("Go to pinned page", "Đến trang đã ghim"),
    ("Previous location", "Vị trí trước"),
    ("Next location", "Vị trí tiếp theo"),
    ("Add location to history", "Thêm vị trí vào lịch sử"),
    ("Clear location history", "Xóa lịch sử vị trí"),
    ("Back (navigation settings)", "Quay lại cài đặt điều hướng"),
    ("Refresh screen", "Làm mới màn hình"),
    ("Reading controls", "Điều khiển đọc"),
    ("Find a setting", "Tìm cài đặt"),
    ("Toggle page turn direction", "Bật/tắt hướng lật trang"),
    (
        "Set page turns right-to-left",
        "Lật trang từ phải sang trái",
    ),
    (
        "Set page turns left-to-right",
        "Lật trang từ trái sang phải",
    ),
    ("Set one page", "Hiển thị một trang"),
    ("Set two columns", "Hiển thị hai cột"),
    ("Set L/R margins: 5", "Đặt lề trái/phải: 5"),
    ("Set L/R margins: 10", "Đặt lề trái/phải: 10"),
    ("Set L/R margins: 15", "Đặt lề trái/phải: 15"),
    ("Set L/R margins: 20", "Đặt lề trái/phải: 20"),
    ("Set L/R margins: 30", "Đặt lề trái/phải: 30"),
    ("Set L/R margins: 50", "Đặt lề trái/phải: 50"),
    ("Set L/R margins: 70", "Đặt lề trái/phải: 70"),
    ("Set L/R margins: 100", "Đặt lề trái/phải: 100"),
    ("Set L/R margins: 140", "Đặt lề trái/phải: 140"),
    ("Set top margin: 5", "Đặt lề trên: 5"),
    ("Set top margin: 10", "Đặt lề trên: 10"),
    ("Set top margin: 15", "Đặt lề trên: 15"),
    ("Set top margin: 20", "Đặt lề trên: 20"),
    ("Set top margin: 30", "Đặt lề trên: 30"),
    ("Set top margin: 50", "Đặt lề trên: 50"),
    ("Set top margin: 70", "Đặt lề trên: 70"),
    ("Set top margin: 100", "Đặt lề trên: 100"),
    ("Set top margin: 140", "Đặt lề trên: 140"),
    ("Set bottom margin: 5", "Đặt lề dưới: 5"),
    ("Set bottom margin: 10", "Đặt lề dưới: 10"),
    ("Set bottom margin: 15", "Đặt lề dưới: 15"),
    ("Set bottom margin: 20", "Đặt lề dưới: 20"),
    ("Set bottom margin: 30", "Đặt lề dưới: 30"),
    ("Set bottom margin: 50", "Đặt lề dưới: 50"),
    ("Set bottom margin: 70", "Đặt lề dưới: 70"),
    ("Set bottom margin: 100", "Đặt lề dưới: 100"),
    ("Set bottom margin: 140", "Đặt lề dưới: 140"),
    (
        "Set top/bottom margin sync: Off",
        "Đồng bộ lề trên/dưới: Tắt",
    ),
    (
        "Set top/bottom margin sync: On",
        "Đồng bộ lề trên/dưới: Bật",
    ),
    ("Pause corner holds", "Tạm dừng giữ góc"),
    ("Show bottom menu", "Hiện trình đơn dưới"),
    ("Previous bookmark", "Dấu trang trước"),
    ("Next bookmark", "Dấu trang tiếp theo"),
    ("First bookmark", "Dấu trang đầu tiên"),
    ("Last bookmark", "Dấu trang cuối cùng"),
    ("Go to latest bookmark", "Đến dấu trang mới nhất"),
    ("Follow nearest link", "Theo liên kết gần nhất"),
    (
        "Follow nearest internal link",
        "Theo liên kết nội bộ gần nhất",
    ),
    ("Select previous text link", "Chọn liên kết văn bản trước"),
    ("Select next text link", "Chọn liên kết văn bản tiếp theo"),
    ("Follow selected text link", "Mở liên kết đã chọn"),
    ("Toggle tap to follow links", "Bật/tắt chạm để mở liên kết"),
    ("Toggle alternative contents", "Bật/tắt mục lục thay thế"),
    ("Toggle custom contents", "Bật/tắt mục lục tùy chỉnh"),
    ("Toggle custom hidden flows", "Bật/tắt luồng ẩn tùy chỉnh"),
    ("Toggle panel zoom", "Bật/tắt thu phóng bảng"),
    ("Toggle status bar", "Bật/tắt thanh trạng thái"),
    (
        "Toggle chapter progress bar",
        "Bật/tắt thanh tiến độ chương",
    ),
    ("Toggle portrait and landscape", "Chuyển giữa màn hình dọc và ngang"),
    ("Rotate 90° clockwise", "Xoay 90° theo chiều kim đồng hồ"),
    ("Rotate 90° counterclockwise", "Xoay 90° ngược chiều kim đồng hồ"),
    ("Rotate 180°", "Xoay 180°"),
    ("Swap page-turn buttons", "Đảo nút lật trang"),
    ("Invert page-turn buttons", "Đảo ngược nút lật trang"),
    ("Normal page-turn buttons", "Nút lật trang bình thường"),
    ("Toggle ignoring long-press on corners", "Bật/tắt bỏ qua nhấn giữ ở góc"),
    ("Lock page touch", "Khóa cảm ứng trang"),
    ("Unlock page touch", "Mở khóa cảm ứng trang"),
    ("Toggle page touch", "Bật/tắt khóa cảm ứng trang"),
    ("Choose recognition language", "Chọn ngôn ngữ nhận dạng"),
    ("Orientation: follow Launcher", "Hướng màn hình: theo Launcher"),
    ("Orientation: upright", "Hướng màn hình: dọc"),
    ("Orientation: upside down", "Hướng màn hình: dọc ngược"),
    ("Orientation: landscape left", "Hướng màn hình: ngang trái"),
    ("Orientation: landscape right", "Hướng màn hình: ngang phải"),
    ("Exit Reader", "Thoát Reader"),
    ("Image dithering: on", "Hòa sắc ảnh: bật"),
    ("Image dithering: off", "Hòa sắc ảnh: tắt"),
    ("Page gap: 0 px", "Khoảng cách trang: 0 px"),
    ("Page gap: 12 px", "Khoảng cách trang: 12 px"),
    ("Page gap: 24 px", "Khoảng cách trang: 24 px"),
    ("Page gap: 48 px", "Khoảng cách trang: 48 px"),
    ("Contrast: 0.8", "Độ tương phản: 0.8"),
    ("Contrast: 1.0", "Độ tương phản: 1.0"),
    ("Contrast: 1.5", "Độ tương phản: 1.5"),
    ("Contrast: 2.0", "Độ tương phản: 2.0"),
    ("Contrast: 4.0", "Độ tương phản: 4.0"),
    ("Contrast: 6.0", "Độ tương phản: 6.0"),
    ("Contrast: 10.0", "Độ tương phản: 10.0"),
    ("Contrast: 50.0", "Độ tương phản: 50.0"),
    ("Crop margin: 0.05 in", "Lề cắt: 0.05 in"),
    ("Crop margin: 0.10 in", "Lề cắt: 0.10 in"),
    ("Crop margin: 0.25 in", "Lề cắt: 0.25 in"),
    ("Crop margin: 0.40 in", "Lề cắt: 0.40 in"),
    ("Crop margin: 0.55 in", "Lề cắt: 0.55 in"),
    ("Crop margin: 0.70 in", "Lề cắt: 0.70 in"),
    ("Crop margin: 0.85 in", "Lề cắt: 0.85 in"),
    ("Crop margin: 1.00 in", "Lề cắt: 1.00 in"),
    ("Reflow spacing: small", "Giãn dòng khi dàn lại: nhỏ"),
    ("Reflow spacing: medium", "Giãn dòng khi dàn lại: vừa"),
    ("Reflow spacing: large", "Giãn dòng khi dàn lại: lớn"),
    ("Reflow columns: 1", "Số cột khi dàn lại: 1"),
    ("Reflow columns: 2", "Số cột khi dàn lại: 2"),
    ("Reflow columns: 3", "Số cột khi dàn lại: 3"),
    ("Reflow word gap: small", "Khoảng cách từ khi dàn lại: nhỏ"),
    ("Reflow word gap: auto", "Khoảng cách từ khi dàn lại: tự động"),
    ("Reflow word gap: large", "Khoảng cách từ khi dàn lại: lớn"),
    ("Reflow quality: low", "Chất lượng dàn lại: thấp"),
    ("Reflow quality: default", "Chất lượng dàn lại: mặc định"),
    ("Reflow quality: high", "Chất lượng dàn lại: cao"),
    ("Reflow alignment: auto", "Căn lề khi dàn lại: tự động"),
    ("Reflow alignment: left", "Căn lề khi dàn lại: trái"),
    ("Reflow alignment: center", "Căn lề khi dàn lại: giữa"),
    ("Reflow alignment: right", "Căn lề khi dàn lại: phải"),
    ("Reflow alignment: justify", "Căn lề khi dàn lại: đều hai bên"),
    ("Continuous scroll: on", "Cuộn liên tục: bật"),
    ("Continuous scroll: off", "Cuộn liên tục: tắt"),
    ("Reflow: on", "Dàn lại trang: bật"),
    ("Reflow: off", "Dàn lại trang: tắt"),
    (
        "Full refresh: never",
        "Làm mới toàn màn hình: không bao giờ",
    ),
    (
        "Full refresh: every page",
        "Làm mới toàn màn hình: mỗi trang",
    ),
    (
        "Full refresh: every 6 pages",
        "Làm mới toàn màn hình: mỗi 6 trang",
    ),
    (
        "Full refresh: every chapter",
        "Làm mới toàn màn hình: mỗi chương",
    ),
    (
        "Day full refresh: never",
        "Làm mới toàn màn hình ban ngày: không bao giờ",
    ),
    (
        "Day full refresh: every page",
        "Làm mới toàn màn hình ban ngày: mỗi trang",
    ),
    (
        "Day full refresh: every 6 pages",
        "Làm mới toàn màn hình ban ngày: mỗi 6 trang",
    ),
    (
        "Day full refresh: every chapter",
        "Làm mới toàn màn hình ban ngày: mỗi chương",
    ),
    (
        "Night full refresh: never",
        "Làm mới toàn màn hình ban đêm: không bao giờ",
    ),
    (
        "Night full refresh: every page",
        "Làm mới toàn màn hình ban đêm: mỗi trang",
    ),
    (
        "Night full refresh: every 6 pages",
        "Làm mới toàn màn hình ban đêm: mỗi 6 trang",
    ),
    (
        "Night full refresh: every chapter",
        "Làm mới toàn màn hình ban đêm: mỗi chương",
    ),
    ("Search reading history", "Tìm trong lịch sử đọc"),
    ("Search collections", "Tìm trong bộ sưu tập"),
    ("Open Documents", "Mở Tài liệu"),
    ("Open collections", "Mở bộ sưu tập"),
    ("Open bookmark browser", "Mở trình duyệt dấu trang"),
    ("Open book metadata archive", "Mở kho siêu dữ liệu sách"),
    ("Open gesture overview", "Mở tổng quan cử chỉ"),
    ("Reading statistics: enable", "Thống kê đọc: bật"),
    ("Reading statistics: disable", "Thống kê đọc: tắt"),
    ("Reading statistics: toggle", "Thống kê đọc: bật/tắt"),
    (
        "Reading statistics: show progress",
        "Thống kê đọc: xem tiến độ",
    ),
    (
        "Reading statistics: show time range",
        "Thống kê đọc: xem khoảng thời gian",
    ),
    (
        "Reading statistics: show calendar view",
        "Thống kê đọc: xem lịch",
    ),
    (
        "Reading statistics: show today's timeline",
        "Thống kê đọc: xem dòng thời gian hôm nay",
    ),
    (
        "Reading statistics: current book",
        "Thống kê đọc: sách hiện tại",
    ),
    (
        "Move current book to archive",
        "Chuyển sách hiện tại vào kho lưu trữ",
    ),
    ("Export annotation transfer file", "Xuất tệp chuyển chú thích"),
    ("Toggle book CSS", "Bật/tắt CSS của sách"),
    ("Dewatermark: on", "Xóa hình mờ: bật"),
    ("Dewatermark: off", "Xóa hình mờ: tắt"),
    ("Crop page", "Cắt lề trang"),
    (
        "Reflow direction: left to right",
        "Hướng dàn lại: trái sang phải",
    ),
    (
        "Reflow direction: right to left",
        "Hướng dàn lại: phải sang trái",
    ),
    ("Reflow direction: vertical", "Hướng dàn lại: dọc"),
    ("Zoom to 2 columns", "Thu phóng theo 2 cột"),
    ("Zoom to 3 columns", "Thu phóng theo 3 cột"),
    ("Zoom to 4 columns", "Thu phóng theo 4 cột"),
    ("Zoom to 2 rows", "Thu phóng theo 2 hàng"),
    ("Zoom to 3 rows", "Thu phóng theo 3 hàng"),
    ("Zoom to 4 rows", "Thu phóng theo 4 hàng"),
    ("Toggle pan order", "Bật/tắt thứ tự lia"),
    ("Toggle vertical pan direction", "Đảo hướng lia dọc"),
    ("Reflow text larger", "Chữ dàn lại lớn hơn"),
    ("Reflow text smaller", "Chữ dàn lại nhỏ hơn"),
    ("Zoom factor: 1.5×", "Hệ số thu phóng: 1.5×"),
    ("Zoom factor: 2×", "Hệ số thu phóng: 2×"),
    ("Zoom factor: 3×", "Hệ số thu phóng: 3×"),
    ("Zoom factor: 4×", "Hệ số thu phóng: 4×"),
    (
        "Enable chapter-boundary refresh",
        "Bật làm mới ở ranh giới chương",
    ),
    (
        "Disable chapter-boundary refresh",
        "Tắt làm mới ở ranh giới chương",
    ),
    (
        "Toggle chapter-boundary refresh",
        "Bật/tắt làm mới ở ranh giới chương",
    ),
    (
        "Skip refresh on chapter second pages",
        "Bỏ qua làm mới ở trang thứ hai của chương",
    ),
    (
        "Refresh on chapter second pages",
        "Làm mới ở trang thứ hai của chương",
    ),
    (
        "Toggle second-page chapter refresh",
        "Bật/tắt làm mới ở trang thứ hai của chương",
    ),
    ("Refresh pages with images", "Làm mới các trang có hình ảnh"),
    (
        "Skip refresh on pages with images",
        "Bỏ qua làm mới ở trang có hình ảnh",
    ),
    (
        "Toggle refresh on pages with images",
        "Bật/tắt làm mới ở trang có hình ảnh",
    ),
    (
        "Toggle publisher page footer",
        "Bật/tắt chân trang của nhà xuất bản",
    ),
    (
        "Toggle publisher page margins",
        "Bật/tắt lề trang của nhà xuất bản",
    ),
    ("Cycle page overlap marker", "Đổi kiểu dấu phần trang"),
    ("Save reading data", "Lưu dữ liệu đọc"),
    ("Export annotations", "Xuất chú thích"),
    ("Highlight styles", "Kiểu đoạn đánh dấu"),
    ("Cycle highlight style", "Đổi kiểu đoạn đánh dấu"),
    ("Cycle highlight action", "Đổi thao tác đoạn đánh dấu"),
    ("Reading font", "Phông chữ đọc"),
    ("Use device fonts", "Dùng phông chữ thiết bị"),
    ("Typography settings", "Cài đặt kiểu chữ"),
    ("Toggle custom hyphenation", "Bật/tắt ngắt từ tùy chỉnh"),
    ("Toggle hanging punctuation", "Bật/tắt dấu câu nhô lề"),
    ("Style tweaks", "Tinh chỉnh kiểu hiển thị"),
    (
        "Edit book-specific style tweak",
        "Sửa tinh chỉnh kiểu cho sách",
    ),
    ("Toggle style tweaks", "Bật/tắt tinh chỉnh kiểu"),
    ("Status bar presets", "Mẫu thanh trạng thái"),
    ("Vocabulary", "Từ vựng"),
    ("Wikipedia lookup", "Tra cứu Wikipedia"),
    ("Translate current page", "Dịch trang hiện tại"),
    ("Automatic page turns", "Tự động lật trang"),
    ("Set read alarm", "Đặt báo thức đọc"),
    ("Set read timer interval", "Đặt khoảng thời gian đọc"),
    ("Start read timer", "Bắt đầu hẹn giờ đọc"),
    (
        "Start read timer if not running",
        "Bắt đầu hẹn giờ đọc nếu chưa chạy",
    ),
    ("Stop read timer", "Dừng hẹn giờ đọc"),
    ("Recent books", "Sách gần đây"),
    ("Book details", "Chi tiết sách"),
    ("Previous chapter", "Chương trước"),
    ("Next chapter", "Chương tiếp theo"),
    ("Book status", "Trạng thái sách"),
    ("Book information", "Thông tin sách"),
    ("Book description", "Mô tả sách"),
    ("Book cover", "Bìa sách"),
    ("Open previous book", "Mở sách trước"),
    (
        "Open previous file in book folder",
        "Mở tệp trước trong thư mục sách",
    ),
    (
        "Open next file in book folder",
        "Mở tệp tiếp theo trong thư mục sách",
    ),
    ("Favorite books", "Sách yêu thích"),
    ("Fit page width", "Vừa chiều rộng trang"),
    ("Fit page height", "Vừa chiều cao trang"),
    ("Zoom to page", "Thu phóng vừa trang"),
    ("Zoom to content", "Thu phóng vừa nội dung"),
    ("Zoom to columns", "Thu phóng vừa cột"),
    ("Zoom to rows", "Thu phóng vừa hàng"),
    ("Manual zoom", "Thu phóng thủ công"),
    ("Change zoom factor", "Đổi hệ số thu phóng"),
    ("Fit content full", "Vừa toàn bộ nội dung"),
    ("Fit content width", "Vừa chiều rộng nội dung"),
    ("Fit content height", "Vừa chiều cao nội dung"),
    (
        "Toggle continuous page scrolling",
        "Bật/tắt cuộn trang liên tục",
    ),
    ("Toggle two-page spread", "Bật/tắt hiển thị hai trang"),
    ("Toggle regional zoom", "Bật/tắt thu phóng vùng"),
    ("Increase font size", "Tăng cỡ chữ"),
    ("Decrease font size", "Giảm cỡ chữ"),
    ("Toggle pages and scrolling", "Bật/tắt chế độ trang và cuộn"),
    (
        "Toggle embedded-text reflow",
        "Bật/tắt dàn lại văn bản nhúng",
    ),
    ("Reflow scan as text", "Dàn lại bản quét thành văn bản"),
    (
        "Prefer embedded text before OCR",
        "Ưu tiên văn bản nhúng trước OCR",
    ),
    ("Force OCR", "Buộc dùng OCR"),
    (
        "Set scan auto-straightening: Off",
        "Đặt tự chỉnh thẳng bản quét: Tắt",
    ),
    (
        "Set scan auto-straightening: 5°",
        "Đặt tự chỉnh thẳng bản quét: 5°",
    ),
    (
        "Set scan auto-straightening: 10°",
        "Đặt tự chỉnh thẳng bản quét: 10°",
    ),
    (
        "Set scan auto-straightening: 15°",
        "Đặt tự chỉnh thẳng bản quét: 15°",
    ),
    (
        "Set scan auto-straightening: 25°",
        "Đặt tự chỉnh thẳng bản quét: 25°",
    ),
    (
        "Set horizontal zoom overlap: 0%",
        "Đặt chồng lấp thu phóng ngang: 0%",
    ),
    (
        "Set horizontal zoom overlap: 12%",
        "Đặt chồng lấp thu phóng ngang: 12%",
    ),
    (
        "Set horizontal zoom overlap: 24%",
        "Đặt chồng lấp thu phóng ngang: 24%",
    ),
    (
        "Set horizontal zoom overlap: 36%",
        "Đặt chồng lấp thu phóng ngang: 36%",
    ),
    (
        "Set horizontal zoom overlap: 48%",
        "Đặt chồng lấp thu phóng ngang: 48%",
    ),
    (
        "Set horizontal zoom overlap: 60%",
        "Đặt chồng lấp thu phóng ngang: 60%",
    ),
    (
        "Set horizontal zoom overlap: 72%",
        "Đặt chồng lấp thu phóng ngang: 72%",
    ),
    (
        "Set horizontal zoom overlap: 84%",
        "Đặt chồng lấp thu phóng ngang: 84%",
    ),
    (
        "Set vertical zoom overlap: 0%",
        "Đặt chồng lấp thu phóng dọc: 0%",
    ),
    (
        "Set vertical zoom overlap: 12%",
        "Đặt chồng lấp thu phóng dọc: 12%",
    ),
    (
        "Set vertical zoom overlap: 24%",
        "Đặt chồng lấp thu phóng dọc: 24%",
    ),
    (
        "Set vertical zoom overlap: 36%",
        "Đặt chồng lấp thu phóng dọc: 36%",
    ),
    (
        "Set vertical zoom overlap: 48%",
        "Đặt chồng lấp thu phóng dọc: 48%",
    ),
    (
        "Set vertical zoom overlap: 60%",
        "Đặt chồng lấp thu phóng dọc: 60%",
    ),
    (
        "Set vertical zoom overlap: 72%",
        "Đặt chồng lấp thu phóng dọc: 72%",
    ),
    (
        "Set vertical zoom overlap: 84%",
        "Đặt chồng lấp thu phóng dọc: 84%",
    ),
    ("Jump back 10 pages", "Lùi 10 trang"),
    ("Jump forward 10 pages", "Tiến 10 trang"),
    ("Set word spacing: Small", "Đặt giãn cách từ: Nhỏ"),
    ("Set word spacing: Medium", "Đặt giãn cách từ: Vừa"),
    ("Set word spacing: Large", "Đặt giãn cách từ: Lớn"),
    ("Set word expansion: None", "Đặt độ giãn từ: Không"),
    ("Set word expansion: Some", "Đặt độ giãn từ: Ít"),
    ("Set word expansion: More", "Đặt độ giãn từ: Nhiều hơn"),
    ("Set font weight: -1", "Đặt độ đậm chữ: -1"),
    ("Set font weight: -0.5", "Đặt độ đậm chữ: -0.5"),
    ("Set font weight: 0", "Đặt độ đậm chữ: 0"),
    ("Set font weight: +0.5", "Đặt độ đậm chữ: +0.5"),
    ("Set font weight: +1", "Đặt độ đậm chữ: +1"),
    ("Set font weight: +1.5", "Đặt độ đậm chữ: +1.5"),
    ("Set font weight: +3", "Đặt độ đậm chữ: +3"),
    ("Set font contrast: 0.80", "Đặt tương phản chữ: 0.80"),
    ("Set font contrast: 1.00", "Đặt tương phản chữ: 1.00"),
    ("Set font contrast: 1.45", "Đặt tương phản chữ: 1.45"),
    ("Set font contrast: 1.90", "Đặt tương phản chữ: 1.90"),
    ("Set font contrast: 2.50", "Đặt tương phản chữ: 2.50"),
    ("Set font contrast: 4.00", "Đặt tương phản chữ: 4.00"),
    ("Set font contrast: 8.00", "Đặt tương phản chữ: 8.00"),
    ("Set font contrast: 15.00", "Đặt tương phản chữ: 15.00"),
    ("Set font hinting: Off", "Đặt làm mịn phông chữ: Tắt"),
    ("Set font hinting: Native", "Đặt làm mịn phông chữ: Gốc"),
    ("Set font hinting: Auto", "Đặt làm mịn phông chữ: Tự động"),
    ("Set font kerning: Off", "Đặt kerning phông chữ: Tắt"),
    ("Set font kerning: Fast", "Đặt kerning phông chữ: Nhanh"),
    ("Set font kerning: Good", "Đặt kerning phông chữ: Tốt"),
    ("Set font kerning: Best", "Đặt kerning phông chữ: Tốt nhất"),
    ("Set publisher CSS: Off", "Đặt CSS nhà xuất bản: Tắt"),
    ("Set publisher CSS: On", "Đặt CSS nhà xuất bản: Bật"),
    ("Set embedded fonts: Off", "Đặt phông nhúng: Tắt"),
    ("Set embedded fonts: On", "Đặt phông nhúng: Bật"),
    ("Set content DPI: Off", "Đặt DPI nội dung: Tắt"),
    ("Set content DPI: 48", "Đặt DPI nội dung: 48"),
    ("Set content DPI: 96", "Đặt DPI nội dung: 96"),
    ("Set content DPI: 167", "Đặt DPI nội dung: 167"),
    ("Set content DPI: 212", "Đặt DPI nội dung: 212"),
    ("Set content DPI: 300", "Đặt DPI nội dung: 300"),
    ("Set image scaling: Fast", "Đặt nội suy hình ảnh: Nhanh"),
    ("Set image scaling: Best", "Đặt nội suy hình ảnh: Tốt nhất"),
    ("Set night images: Original", "Đặt hình ảnh ban đêm: Gốc"),
    (
        "Set night images: Inverted",
        "Đặt hình ảnh ban đêm: Đảo màu",
    ),
    ("Set page mode: Paged", "Đặt chế độ trang: Lật trang"),
    ("Set page mode: Continuous", "Đặt chế độ trang: Liên tục"),
    (
        "Set top status header: Off",
        "Đặt thanh trạng thái trên: Tắt",
    ),
    (
        "Set top status header: On",
        "Đặt thanh trạng thái trên: Bật",
    ),
    ("Set render mode: Legacy", "Đặt chế độ kết xuất: Cũ"),
    ("Set render mode: Flat", "Đặt chế độ kết xuất: Phẳng"),
    ("Set render mode: Book", "Đặt chế độ kết xuất: Sách"),
    ("Set render mode: Web", "Đặt chế độ kết xuất: Web"),
];

fn vietnamese_dispatcher_label(english: &str) -> Option<&'static str> {
    VIETNAMESE_DISPATCHER_LABELS
        .iter()
        .find_map(|(source, translated)| (*source == english).then_some(*translated))
}

fn vietnamese_dispatcher_english(label: &str) -> Option<&'static str> {
    VIETNAMESE_DISPATCHER_LABELS
        .iter()
        .find_map(|(english, translated)| (*translated == label).then_some(*english))
}

// Fixed Reader screen headers. This table is used only for the screen title,
// never for a document title, collection name, author, or other user text.
const SCREEN_TITLES: &[(&str, &str)] = &[
    ("Book actions", "Thao tác với sách"),
    ("View settings", "Cài đặt hiển thị"),
    ("Panel zoom options", "Tùy chọn thu phóng khung"),
    ("Recognition language", "Ngôn ngữ nhận dạng"),
    ("Shortcut", "Lối tắt"),
    ("Reset this document?", "Đặt lại tài liệu này?"),
    ("Filter recently read", "Lọc sách đọc gần đây"),
    ("File search options", "Tùy chọn tìm tệp"),
    ("Export format options", "Tùy chọn định dạng xuất"),
    ("Collection options", "Tùy chọn bộ sưu tập"),
    ("Arrange books", "Sắp xếp sách"),
    ("Select books", "Chọn sách"),
    ("Copy to collection", "Sao chép vào bộ sưu tập"),
    ("Move to collection", "Chuyển sang bộ sưu tập"),
    ("Connected folders", "Thư mục liên kết"),
    ("Arrange collections", "Sắp xếp bộ sưu tập"),
    ("Enter shortcut name", "Nhập tên lối tắt"),
    ("All collections", "Mọi bộ sưu tập"),
    ("Footnote", "Chú thích"),
    ("Reader", "Trình đọc"),
    ("Favorites", "Yêu thích"),
    ("Recently read", "Đã đọc gần đây"),
    ("Authors", "Tác giả"),
    ("Unknown author", "Tác giả không xác định"),
    ("Find a document", "Tìm tài liệu"),
    ("Folder order", "Thứ tự thư mục"),
    ("Library organization", "Tổ chức thư viện"),
    ("Move to archive", "Chuyển vào lưu trữ"),
    ("Archive folder", "Thư mục lưu trữ"),
    ("Books", "Sách"),
    ("Book details", "Chi tiết sách"),
    ("Book rating and review", "Đánh giá và nhận xét sách"),
    ("Collection name", "Tên bộ sưu tập"),
    ("Remove collection?", "Xóa bộ sưu tập?"),
    ("Reading controls", "Điều khiển đọc"),
    ("Interface language", "Ngôn ngữ giao diện"),
    ("Notifications", "Thông báo"),
    ("Past notifications", "Thông báo trước đây"),
    ("Navigation settings", "Cài đặt điều hướng"),
    ("Back and opening position", "Quay lại và vị trí mở sách"),
    ("Page turns", "Lật trang"),
    ("Tap zones", "Vùng chạm"),
    ("Tap zone sizes", "Kích thước vùng chạm"),
    ("Defaults for new books", "Mặc định cho sách mới"),
    ("Reading guides", "Đường hướng dẫn đọc"),
    ("About reading guides", "Giới thiệu đường hướng dẫn đọc"),
    ("Bookmarks and notes", "Dấu trang và ghi chú"),
    ("Annotation exchange", "Trao đổi chú thích"),
    ("Import annotation transfer", "Nhập bản chuyển chú thích"),
    ("Highlight list text", "Văn bản danh sách tô sáng"),
    ("Selection dialog position", "Vị trí hộp thoại chọn"),
    ("Long-press on text", "Nhấn giữ văn bản"),
    ("Very long press interval", "Khoảng nhấn giữ rất lâu"),
    ("Highlight prompt", "Lời nhắc tô sáng"),
    ("Reading status bar", "Thanh trạng thái đọc"),
    ("Item maximum width", "Chiều rộng tối đa của mục"),
    ("Header battery status", "Trạng thái pin thanh trên"),
    ("Status bar font", "Phông thanh trạng thái"),
    ("Custom footer text", "Văn bản chân trang tùy chỉnh"),
    ("Custom text tokens", "Mã văn bản tùy chỉnh"),
    ("Status bar presets", "Mẫu thanh trạng thái"),
    ("Status bar preset", "Mẫu thanh trạng thái"),
    ("Delete status bar preset?", "Xóa mẫu thanh trạng thái?"),
    ("Name status bar preset", "Đặt tên mẫu thanh trạng thái"),
    ("At the end of a book", "Khi đọc hết sách"),
    ("Save reading data", "Lưu dữ liệu đọc"),
    ("Custom hidden flows", "Phần ẩn tùy chỉnh"),
    ("Chapter navigation", "Điều hướng chương"),
    ("Reading gestures", "Cử chỉ đọc"),
    ("Menu activation", "Mở trình đơn"),
    ("Scrolling", "Cuộn"),
    ("Preset multiswipes", "Cử chỉ đa hướng đặt sẵn"),
    ("Custom multiswipes", "Cử chỉ đa hướng tùy chỉnh"),
    ("Record a multiswipe", "Ghi cử chỉ đa hướng"),
    ("Multiswipe action", "Tác vụ cử chỉ đa hướng"),
    ("Remove multiswipe?", "Xóa cử chỉ đa hướng?"),
    ("Gesture overview", "Tổng quan cử chỉ"),
    ("Reading data", "Dữ liệu đọc"),
    ("Clear recognized text?", "Xóa văn bản đã nhận dạng?"),
    ("Preview restore", "Xem trước khôi phục"),
    ("KOReader annotations", "Chú thích KOReader"),
    ("KOReader reading position", "Vị trí đọc KOReader"),
    ("PDF annotations", "Chú thích PDF"),
    ("Export annotations", "Xuất chú thích"),
    ("Selection HTML", "HTML vùng chọn"),
    ("Export settings", "Cài đặt xuất"),
    ("Export / import folder", "Thư mục xuất / nhập"),
    ("Export folder", "Thư mục xuất"),
    ("Filename tokens", "Mã tên tệp"),
    ("Go to page", "Đến trang"),
    ("Page numbering", "Đánh số trang"),
    ("Content zoom", "Thu phóng nội dung"),
    ("Font size", "Cỡ chữ"),
    ("Line spacing", "Giãn dòng"),
    ("Saved word spacing", "Khoảng cách từ đã lưu"),
    ("Word spacing", "Khoảng cách từ"),
    ("Automatic page turns", "Tự động lật trang"),
    ("Corner hold pause", "Tạm dừng giữ góc"),
    ("Scroll activation delay", "Độ trễ kích hoạt cuộn"),
    ("Horizontal overlap", "Phần chồng ngang"),
    ("Vertical overlap", "Phần chồng dọc"),
    ("Crop margin", "Lề cắt"),
    ("Left and right margins", "Lề trái và phải"),
    ("Progress bar width", "Chiều rộng thanh tiến độ"),
    ("Progress bar margins", "Lề thanh tiến độ"),
    ("Battery threshold", "Ngưỡng pin"),
    ("Footer text size", "Cỡ chữ chân trang"),
    ("Footer item height", "Chiều cao mục chân trang"),
    ("Footer bottom margin", "Lề dưới chân trang"),
    ("Custom text repetitions", "Số lần lặp văn bản tùy chỉnh"),
    ("Margin label size", "Cỡ nhãn lề"),
    ("Characters per page", "Số ký tự mỗi trang"),
    ("Page numbering defaults", "Mặc định đánh số trang"),
    ("Publisher page numbers", "Số trang nhà xuất bản"),
    ("Stable page number list", "Danh sách số trang cố định"),
    ("Pages", "Trang"),
    ("Skim", "Đọc lướt"),
    ("Book map", "Sơ đồ sách"),
    ("Automatic scroll distance", "Khoảng cuộn tự động"),
    ("Fixed-page pan", "Di chuyển trang cố định"),
    ("Location history", "Lịch sử vị trí"),
    ("Recognize text", "Nhận dạng văn bản"),
    ("Unlock PDF", "Mở khóa PDF"),
    ("Contents", "Mục lục"),
    ("Search contents", "Tìm trong mục lục"),
    ("Contents settings", "Cài đặt mục lục"),
    ("Custom contents", "Mục lục tùy chỉnh"),
    ("Edit chapters", "Sửa chương"),
    ("Choose a bookmark", "Chọn dấu trang"),
    ("Hyphenate", "Ngắt từ"),
    ("Chapter title", "Tên chương"),
    ("Generated outline", "Dàn ý tạo tự động"),
    ("Links on this page", "Liên kết trên trang này"),
    ("Links", "Liên kết"),
    ("Footnote popup font size", "Cỡ chữ cửa sổ chú thích"),
    ("Bookmarks", "Dấu trang"),
    ("Text settings", "Cài đặt văn bản"),
    ("Reading font", "Phông chữ đọc"),
    ("Reading profiles", "Hồ sơ đọc"),
    ("Document defaults", "Mặc định tài liệu"),
    ("Default render mode", "Chế độ kết xuất mặc định"),
    ("Typography rules", "Quy tắc kiểu chữ"),
    ("Hyphenation", "Ngắt từ"),
    ("Hyphenation defaults", "Mặc định ngắt từ"),
    ("Hyphenation limits", "Giới hạn ngắt từ"),
    ("Font size rendering", "Cách hiển thị cỡ chữ"),
    (
        "Default font size rendering",
        "Cách hiển thị cỡ chữ mặc định",
    ),
    ("Style tweaks", "Điều chỉnh kiểu"),
    ("Spacing between paragraphs", "Khoảng cách giữa đoạn"),
    ("Footnote options", "Tùy chọn chú thích"),
    ("Style tweak", "Điều chỉnh kiểu"),
    ("Images", "Hình ảnh"),
    ("Tables", "Bảng"),
    ("Pseudo-elements", "Phần tử giả"),
    ("List items", "Mục danh sách"),
    ("Normal line height", "Chiều cao dòng thông thường"),
    ("In-page footnote size", "Cỡ chú thích trong trang"),
    ("Default footnote size", "Cỡ chú thích mặc định"),
    ("Import CSS", "Nhập CSS"),
    ("Review CSS", "Xem lại CSS"),
    ("Book CSS", "CSS của sách"),
    ("Clear book CSS?", "Xóa CSS sách?"),
    ("Opening file path", "Đường dẫn tệp mở"),
    ("Opening folder path", "Đường dẫn thư mục mở"),
    ("Closing file path", "Đường dẫn tệp đóng"),
    ("Name reading profile", "Đặt tên hồ sơ đọc"),
    ("Reading profile", "Hồ sơ đọc"),
    ("Included settings", "Cài đặt bao gồm"),
    ("Saved profile values", "Giá trị hồ sơ đã lưu"),
    ("Saved page margins", "Lề trang đã lưu"),
    ("Saved font rendering", "Cách hiển thị chữ đã lưu"),
    ("Saved book rendering", "Cách hiển thị sách đã lưu"),
    ("Find in book", "Tìm trong sách"),
    ("Search results", "Kết quả tìm kiếm"),
    ("Search settings", "Cài đặt tìm kiếm"),
    ("Find a setting", "Tìm cài đặt"),
    ("Settings results", "Kết quả tìm cài đặt"),
    ("Recent searches", "Tìm kiếm gần đây"),
    ("Find bookmarks", "Tìm dấu trang"),
    ("Bookmark search results", "Kết quả tìm dấu trang"),
    ("Saved marks", "Dấu đã lưu"),
    ("Highlight", "Tô sáng"),
    ("Remove highlight?", "Xóa đoạn tô sáng?"),
    ("Add note", "Thêm ghi chú"),
    ("Edit note", "Sửa ghi chú"),
    ("Dictionary", "Từ điển"),
    ("Online lookup", "Tra cứu trực tuyến"),
    ("Online lookup history", "Lịch sử tra cứu trực tuyến"),
    ("Translation settings", "Cài đặt dịch"),
    ("Wikipedia settings", "Cài đặt Wikipedia"),
    ("Dictionary history", "Lịch sử từ điển"),
    ("Vocabulary", "Từ vựng"),
    ("Word review", "Ôn tập từ"),
    ("Reading context", "Ngữ cảnh đọc"),
    ("Vocabulary options", "Tùy chọn từ vựng"),
    ("Vocabulary books", "Sách trong danh sách từ vựng"),
    ("Find a saved word", "Tìm từ đã lưu"),
    ("Dictionaries", "Từ điển"),
    ("Dictionary settings", "Cài đặt từ điển"),
    ("Dictionary downloads", "Tải từ điển"),
    ("Dictionary details", "Chi tiết từ điển"),
    ("Available dictionaries", "Từ điển hiện có"),
    ("Filter dictionaries", "Lọc từ điển"),
    ("All", "Tất cả"),
    ("Same-language", "Cùng ngôn ngữ"),
    ("Bilingual", "Song ngữ"),
    (
        "No dictionaries match this filter",
        "Không có từ điển phù hợp",
    ),
    ("Language pair", "Cặp ngôn ngữ"),
    ("Entries", "Mục từ"),
    ("License", "Giấy phép"),
    ("License information", "Thông tin giấy phép"),
    ("Package source", "Nguồn gói dữ liệu"),
    ("Catalogue source", "Nguồn danh mục"),
    ("Installed", "Đã cài đặt"),
    ("Download and install", "Tải xuống và cài đặt"),
    ("entries", "mục từ"),
    ("dictionary", "từ điển"),
    ("dictionaries", "từ điển"),
    ("Language unavailable", "Ngôn ngữ không khả dụng"),
    ("Dictionary unavailable", "Từ điển không khả dụng"),
    ("Available in dictionary lookup", "Có thể tra cứu"),
    ("OCR language packs", "Gói ngôn ngữ OCR"),
    ("OCR language details", "Chi tiết ngôn ngữ OCR"),
    (
        "CJK selection look-ahead",
        "Số ký tự xem trước khi chọn từ CJK",
    ),
    (
        "About book metadata",
        "Giới thiệu lưu trữ siêu dữ liệu sách",
    ),
    ("All books", "Tất cả sách"),
    ("Apply on book closing", "Áp dụng khi đóng sách"),
    ("Apply on Reader start", "Áp dụng khi Reader khởi động"),
    ("Apply on book opening", "Áp dụng khi mở sách"),
    ("Archived book", "Sách đã lưu trữ"),
    ("Archived books", "Sách đã lưu trữ"),
    ("Back in Reader", "Quay lại Reader"),
    ("Back in file browser", "Quay lại trình duyệt tệp"),
    ("Back to exit", "Quay lại để thoát"),
    ("Book description", "Mô tả sách"),
    ("Book information", "Thông tin sách"),
    ("Book metadata archive", "Lưu trữ siêu dữ liệu sách"),
    ("Book metadata location", "Vị trí siêu dữ liệu sách"),
    ("Book reading sessions", "Phiên đọc sách"),
    ("Book shortcuts", "Lối tắt sách"),
    ("Book statistics", "Thống kê sách"),
    ("Bookmark browser", "Trình duyệt dấu trang"),
    ("Bookmark filters", "Bộ lọc dấu trang"),
    ("Bookmark font size", "Cỡ chữ dấu trang"),
    ("Bookmark sources", "Nguồn dấu trang"),
    ("Books by day", "Sách theo ngày"),
    ("Books by month", "Sách theo tháng"),
    ("Books by week", "Sách theo tuần"),
    ("Books per calendar day", "Sách theo ngày trên lịch"),
    ("Books read", "Sách đã đọc"),
    ("Books read that day", "Sách đã đọc trong ngày"),
    ("Books with matches", "Sách có kết quả"),
    ("Browse folder", "Duyệt thư mục"),
    ("Button layout preview", "Xem trước bố cục nút"),
    ("Calendar week starts", "Ngày bắt đầu tuần"),
    ("Choose a book", "Chọn sách"),
    ("Choose a book or folder", "Chọn sách hoặc thư mục"),
    ("Choose a folder", "Chọn thư mục"),
    ("Choose a keyword", "Chọn từ khóa"),
    ("Choose a language", "Chọn ngôn ngữ"),
    ("Choose a series", "Chọn bộ sách"),
    (
        "Choose a statistics database",
        "Chọn cơ sở dữ liệu thống kê",
    ),
    ("Choose an author", "Chọn tác giả"),
    ("Choose books", "Chọn sách"),
    ("Choose collections", "Chọn bộ sưu tập"),
    ("Choose marks", "Chọn dấu"),
    ("Choose notes", "Chọn ghi chú"),
    ("Closing book metadata", "Siêu dữ liệu khi đóng sách"),
    ("Closing collections", "Bộ sưu tập khi đóng"),
    ("Closing conditions", "Điều kiện khi đóng"),
    ("Closing orientations", "Hướng màn hình khi đóng"),
    ("Closing time window", "Khoảng thời gian khi đóng"),
    ("Confirm statistics reset", "Xác nhận đặt lại thống kê"),
    ("Customize buttons", "Tùy chỉnh nút"),
    ("Daily reading history", "Lịch sử đọc hằng ngày"),
    ("Default language", "Ngôn ngữ mặc định"),
    ("Delete dictionary preset?", "Xóa mẫu từ điển?"),
    ("Dictionary preset", "Mẫu từ điển"),
    ("Dictionary presets", "Các mẫu từ điển"),
    ("Enter hour", "Nhập giờ"),
    ("Enter minute", "Nhập phút"),
    ("Entry font size", "Cỡ chữ mục từ"),
    ("Execution delay", "Độ trễ thực thi"),
    ("Export format", "Định dạng xuất"),
    ("Export highlight colors", "Màu tô sáng khi xuất"),
    ("Export highlights", "Xuất phần tô sáng"),
    ("Export options", "Tùy chọn xuất"),
    ("Exporting highlights", "Đang xuất phần tô sáng"),
    ("Fallback language", "Ngôn ngữ dự phòng"),
    ("Find saved marks", "Tìm dấu đã lưu"),
    ("Fingerprint metadata", "Siêu dữ liệu dấu vân tay"),
    ("Folder shortcut action", "Tác vụ lối tắt thư mục"),
    ("Front light", "Đèn trước"),
    ("Gray highlight opacity", "Độ mờ tô sáng xám"),
    ("Gray selection opacity", "Độ mờ vùng chọn xám"),
    ("Highlight color filter", "Bộ lọc màu tô sáng"),
    ("Highlight line height", "Chiều cao dòng tô sáng"),
    ("Import KOReader statistics", "Nhập thống kê KOReader"),
    ("Letters after the break", "Số chữ sau điểm ngắt"),
    ("Letters before the break", "Số chữ trước điểm ngắt"),
    ("Line intensity", "Cường độ dòng"),
    ("Line thickness", "Độ dày dòng"),
    ("Lookup language", "Ngôn ngữ tra cứu"),
    ("Main language", "Ngôn ngữ chính"),
    ("Margin from the edges", "Lề so với cạnh"),
    ("Max lines per bookmark", "Số dòng tối đa mỗi dấu trang"),
    ("Max lines per result", "Số dòng tối đa mỗi kết quả"),
    ("Maximum", "Tối đa"),
    ("Maximum buttons in row", "Số nút tối đa mỗi hàng"),
    ("Minimum", "Tối thiểu"),
    ("Move guides inward", "Dịch đường hướng dẫn vào trong"),
    ("Multiple-book filename", "Tên tệp cho nhiều sách"),
    ("Name dictionary preset", "Đặt tên mẫu từ điển"),
    ("Open last-read book", "Mở sách đọc gần nhất"),
    ("Opening book metadata", "Siêu dữ liệu khi mở sách"),
    ("Opening collections", "Bộ sưu tập khi mở"),
    ("Opening orientations", "Hướng màn hình khi mở"),
    ("Opening time window", "Khoảng thời gian khi mở"),
    ("Reading by day", "Lượt đọc theo ngày"),
    ("Reading calendar", "Lịch đọc"),
    ("Reading progress", "Tiến độ đọc"),
    ("Reading statistics", "Thống kê đọc"),
    ("Reading timeline", "Dòng thời gian đọc"),
    ("Remove marks", "Xóa dấu"),
    ("Remove note", "Xóa ghi chú"),
    ("Remove notes", "Xóa ghi chú"),
    ("Reset reading statistics", "Đặt lại thống kê đọc"),
    ("Restore default layout?", "Khôi phục bố cục mặc định?"),
    ("Results per page", "Số kết quả mỗi trang"),
    ("Rows per page", "Số hàng mỗi trang"),
    ("Saved mark", "Dấu đã lưu"),
    ("Single-book filename", "Tên tệp cho một sách"),
    ("Sort and toggle buttons", "Nút sắp xếp và bật tắt"),
    ("Source language", "Ngôn ngữ nguồn"),
    ("Statistics by book", "Thống kê theo sách"),
    ("Statistics settings", "Cài đặt thống kê"),
    ("Time range", "Khoảng thời gian"),
    ("Unavailable dictionaries", "Từ điển không khả dụng"),
    ("Update dictionary preset?", "Cập nhật mẫu từ điển?"),
    ("Warmth", "Độ ấm"),
    ("Wikipedia topic", "Chủ đề Wikipedia"),
    ("Words in context", "Số từ trong ngữ cảnh"),
    ("Add multiswipe action", "Thêm tác vụ cử chỉ đa hướng"),
    ("Book map settings", "Cài đặt sơ đồ sách"),
    ("Choose gesture action", "Chọn tác vụ cử chỉ"),
    ("Delete PDF highlights?", "Xóa phần tô sáng trong PDF?"),
    ("Double-tap interval", "Khoảng thời gian chạm đúp"),
    ("Duration format", "Định dạng thời lượng"),
    ("Edit multiswipe action", "Sửa tác vụ cử chỉ đa hướng"),
    ("Font test", "Thử phông chữ"),
    ("Gesture QuickMenu options", "Tùy chọn menu nhanh cử chỉ"),
    ("Gesture QuickMenu position", "Vị trí menu nhanh cử chỉ"),
    (
        "Gesture action behavior",
        "Cách hoạt động của tác vụ cử chỉ",
    ),
    ("Gesture sequence action", "Tác vụ trong chuỗi cử chỉ"),
    ("Import vocabulary", "Nhập từ vựng"),
    ("Keyboard tap interval", "Khoảng thời gian chạm bàn phím"),
    ("Library layout", "Bố cục thư viện"),
    ("Long-press interval", "Khoảng thời gian nhấn giữ"),
    ("Monospace font scaling", "Tỷ lệ phóng đại phông đơn cách"),
    (
        "Multiswipe action behavior",
        "Cách hoạt động của cử chỉ đa hướng",
    ),
    ("Multiswipe action sequence", "Chuỗi tác vụ cử chỉ đa hướng"),
    ("Pages to turn", "Số trang cần lật"),
    ("Panel zoom", "Thu phóng khung nội dung"),
    ("Profile actions", "Tác vụ hồ sơ"),
    ("Profile rotation modes", "Chế độ xoay theo hồ sơ"),
    ("Quick menu options", "Tùy chọn menu nhanh"),
    ("Quick menu position", "Vị trí menu nhanh"),
    ("Rename gesture action", "Đổi tên tác vụ cử chỉ"),
    ("Rename quick menu action", "Đổi tên tác vụ menu nhanh"),
    (
        "Saved fixed-page zoom",
        "Mức thu phóng trang cố định đã lưu",
    ),
    ("Saved profile font", "Phông chữ hồ sơ đã lưu"),
    ("Scan white level", "Mức trắng quét"),
    ("Swipe interval", "Khoảng thời gian vuốt"),
    ("Tap interval", "Khoảng thời gian chạm"),
    ("Two-finger tap duration", "Thời lượng chạm hai ngón"),
    ("Wikipedia article folder", "Thư mục bài viết Wikipedia"),
    ("Write PDF highlights?", "Ghi phần tô sáng vào PDF?"),
    ("Zoom factor", "Hệ số thu phóng"),
];

// Names originate only from Reader's top Navigation group. The paired English
// strings are also search aliases; no title supplied by a document belongs here.
const NAVIGATION_LABELS: &[(&str, &str)] = &[
    ("Review annotation transfer", "Xem bản chuyển chú thích"),
    ("Contents", "Mục lục"),
    ("Bookmarks", "Dấu trang"),
    ("Contents settings", "Cài đặt mục lục"),
    ("Remove bookmark", "Xóa dấu trang"),
    ("Add bookmark", "Thêm dấu trang"),
    ("Go to page", "Đến trang"),
    ("Previous chapter", "Chương trước"),
    ("Next chapter", "Chương tiếp"),
    ("Book map", "Sơ đồ sách"),
    ("Custom hidden flows", "Phần ẩn tùy chỉnh"),
    ("Page browser", "Xem các trang"),
    ("Skim", "Đọc lướt"),
    ("Chapter navigation", "Chuyển chương"),
    ("Auto turn", "Tự lật trang"),
    ("Hide non-linear fragments", "Ẩn phần không liên tục"),
    (
        "Default for non-linear fragments",
        "Mặc định cho phần không liên tục",
    ),
    ("Page numbering", "Đánh số trang"),
    ("Stable page number list", "Danh sách số trang cố định"),
    ("Stable pages in footer", "Trang cố định ở chân trang"),
    ("Printed pages in footer", "Trang in ở chân trang"),
    ("Stable pages in margin", "Trang cố định ở lề"),
    ("Printed pages in margin", "Trang in ở lề"),
    ("Links on this page", "Liên kết trên trang"),
    ("Previous location", "Vị trí trước"),
    ("Next location", "Vị trí tiếp"),
    ("Location history", "Lịch sử vị trí"),
    ("Footnote previews", "Xem trước chú thích"),
    ("Preview more links", "Xem trước thêm liên kết"),
    ("Previous saved mark", "Dấu đã lưu trước"),
    ("Next saved mark", "Dấu đã lưu tiếp"),
    ("Previous page bookmark", "Dấu trang trước"),
    ("Next page bookmark", "Dấu trang tiếp"),
    ("First saved mark", "Dấu đã lưu đầu tiên"),
    ("Last saved mark", "Dấu đã lưu cuối cùng"),
    ("Latest saved mark", "Dấu mới lưu nhất"),
];

// Titles in the Reader-owned Search group; values also supply reverse search aliases.
const SEARCH_LABELS: &[(&str, &str)] = &[
    ("Find in document", "Tìm trong tài liệu"),
    ("Search settings", "Cài đặt tìm kiếm"),
    ("Translate page", "Dịch trang"),
    ("Search results", "Kết quả tìm kiếm"),
    ("Search history", "Lịch sử tìm kiếm"),
    ("Find bookmarks", "Tìm dấu trang"),
    ("Find a setting", "Tìm cài đặt"),
    ("Find a document", "Tìm tài liệu"),
    ("Dictionary lookup", "Tra từ điển"),
    ("Wikipedia", "Wikipedia"),
    ("Wikipedia settings", "Cài đặt Wikipedia"),
    ("Online history", "Lịch sử tra cứu trực tuyến"),
    ("Translation settings", "Cài đặt dịch"),
    ("Dictionary history", "Lịch sử từ điển"),
    ("Vocabulary", "Từ vựng"),
    ("Dictionaries", "Từ điển"),
];

// Arabic is intentionally partial. Keep this catalogue to fixed Reader UI
// labels; book, author, query, file and other user text must remain untouched.
const ARABIC_COMMON_LABELS: &[(&str, &str)] = &[
    ("Book actions", "إجراءات الكتاب"),
    ("Setting name", "اسم الإعداد"),
    ("Enter a setting name", "أدخل اسم الإعداد"),
    ("No matching settings", "لا توجد إعدادات مطابقة"),
    ("Search languages", "البحث عن اللغات"),
    ("Enter a language", "أدخل لغة"),
    ("No matching languages", "لا توجد لغات مطابقة"),
    ("Languages", "اللغات"),
    ("Toggle front light", "تبديل الإضاءة الأمامية"),
    ("Interface language", "لغة الواجهة"),
    ("Reading status", "حالة القراءة"),
    ("Reading progress", "تقدم القراءة"),
    ("Unread", "غير مقروء"),
    ("Reading", "قيد القراءة"),
    ("On hold", "معلق"),
    ("Finished", "مكتمل"),
    ("Not started", "لم يبدأ"),
    ("Progress unavailable", "التقدم غير متاح"),
    ("Show bottom menu", "إظهار القائمة السفلية"),
    ("Toggle status bar", "تبديل شريط الحالة"),
    ("Documents", "الوثائق"),
    ("Pages", "الصفحات"),
    ("Controls", "عناصر التحكم"),
    ("Exit", "خروج"),
    ("Navigation", "التنقل"),
    ("Appearance", "المظهر"),
    ("Settings", "الإعدادات"),
    ("On", "تشغيل"),
    ("Off", "إيقاف"),
    ("Tools", "أدوات"),
    ("Search", "بحث"),
    ("Editions", "الإصدارات"),
    ("Wikipedia editions", "إصدارات ويكيبيديا"),
    ("Other editions", "إصدارات أخرى"),
    ("Article versions", "نسخ المقالة"),
    ("Library", "المكتبة"),
    ("Contents", "المحتويات"),
    ("Bookmarks", "الإشارات المرجعية"),
    ("Highlights", "التظليلات"),
    ("Find", "بحث"),
    ("Go to", "الانتقال إلى"),
    ("View", "عرض"),
    ("Text", "النص"),
    ("Scan", "مسح ضوئي"),
    ("All collections", "كل المجموعات"),
    ("Reader", "القارئ"),
    ("Reading controls", "عناصر التحكم بالقراءة"),
    ("Reading gestures", "إيماءات القراءة"),
    ("Reading font", "خط القراءة"),
    ("Typography settings", "إعدادات الطباعة"),
    ("Typography rules", "قواعد الطباعة"),
    ("Font size", "حجم الخط"),
    ("Default font size rendering", "طريقة عرض حجم الخط الافتراضي"),
    ("Line spacing", "تباعد الأسطر"),
    ("Dictionary", "القاموس"),
    (
        "No dictionaries match this filter",
        "لا توجد قواميس تطابق عامل التصفية",
    ),
    ("Translation settings", "إعدادات الترجمة"),
    ("Wikipedia settings", "إعدادات ويكيبيديا"),
    ("Bookmarks and notes", "الإشارات المرجعية والملاحظات"),
    ("Footnote", "حاشية سفلية"),
    ("Links", "الروابط"),
    ("Search results", "نتائج البحث"),
    ("Page browser", "متصفح الصفحات"),
    ("Skim", "استعراض"),
    ("Book map", "خريطة الكتاب"),
    ("Go to page", "الانتقال إلى الصفحة"),
    ("Open in book", "فتح في الكتاب"),
    ("Look up", "بحث"),
    ("Scan link", "مسح الرابط"),
    ("Link address", "عنوان الرابط"),
    ("QR code", "رمز QR"),
    ("Read online", "القراءة عبر الإنترنت"),
    ("Read saved EPUB", "قراءة ملف EPUB المحفوظ"),
    (
        "This article has a saved EPUB in Documents.",
        "توجد نسخة EPUB محفوظة لهذه المقالة في مجلد Documents.",
    ),
    ("Close", "إغلاق"),
    ("First page", "الصفحة الأولى"),
    ("Last page", "الصفحة الأخيرة"),
    ("Previous chapter", "الفصل السابق"),
    ("Next chapter", "الفصل التالي"),
    ("Previous location", "الموضع السابق"),
    ("Next location", "الموضع التالي"),
    ("Book details", "تفاصيل الكتاب"),
    ("About book metadata", "حول بيانات الكتاب الوصفية"),
    ("Find in book", "البحث في الكتاب"),
    ("Back", "رجوع"),
    ("Done", "تم"),
    ("Cancel", "إلغاء"),
    ("Previous", "السابق"),
    ("Next", "التالي"),
    ("Page", "صفحة"),
    ("Chapter", "فصل"),
    ("Select", "تحديد"),
    ("Highlight", "تمييز"),
    ("Copy", "نسخ"),
    ("Add note", "إضافة ملاحظة"),
    ("Translate", "ترجمة"),
    ("Current page", "الصفحة الحالية"),
    ("Progress", "التقدم"),
    ("Status bar", "شريط الحالة"),
    ("Bookmark", "إشارة مرجعية"),
    ("Options", "خيارات"),
    ("More", "المزيد"),
    ("Note", "ملاحظة"),
    ("Follow link", "فتح الرابط"),
    ("View HTML", "عرض HTML"),
    ("Hyphenate", "تجزئة الكلمات"),
    ("Highlight · choose style", "تمييز · اختيار النمط"),
    ("Highlight · choose color", "تمييز · اختيار اللون"),
    ("Lighten", "تفتيح"),
    ("Underline", "تسطير"),
    ("Strikethrough", "يتوسطه خط"),
    ("Invert", "عكس الألوان"),
    ("Red", "أحمر"),
    ("Orange", "برتقالي"),
    ("Yellow", "أصفر"),
    ("Green", "أخضر"),
    ("Olive", "زيتوني"),
    ("Cyan", "سماوي"),
    ("Blue", "أزرق"),
    ("Purple", "أرجواني"),
    ("Gray", "رمادي"),
    ("Reading profiles", "ملفات القراءة"),
    ("Reading guides", "إرشادات القراءة"),
    ("Switch to pages", "التبديل إلى الصفحات"),
    (
        "Switch to continuous scroll",
        "التبديل إلى التمرير المتواصل",
    ),
    ("Larger text", "تكبير النص"),
    ("Smaller text", "تصغير النص"),
    ("Set font size", "تحديد حجم الخط"),
    ("Wider margins", "توسيع الهوامش"),
    ("Narrower margins", "تضييق الهوامش"),
    ("More line spacing", "زيادة تباعد الأسطر"),
    ("Less line spacing", "تقليل تباعد الأسطر"),
    ("Text alignment", "محاذاة النص"),
    ("Hyphenation", "تجزئة الكلمات"),
    ("Use regular body text", "استخدام نص عادي"),
    ("Use bold body text", "استخدام نص عريض"),
    ("Use publisher fonts", "استخدام خطوط الناشر"),
    ("Use selected reading font", "استخدام خط القراءة المحدد"),
    ("Reset text settings", "إعادة ضبط إعدادات النص"),
    ("Zoom to page", "تكبير الصفحة"),
    ("Zoom to content", "تكبير المحتوى"),
    ("Manual zoom", "تكبير يدوي"),
    ("Fit full", "ملاءمة كاملة"),
    ("Fit page", "ملاءمة الصفحة"),
    ("Fit width", "ملاءمة العرض"),
    ("Fit height", "ملاءمة الارتفاع"),
    ("Rotate", "تدوير"),
    ("One page", "صفحة واحدة"),
    ("Two pages", "صفحتان"),
    ("Page turns", "تقليب الصفحات"),
    ("Scroll", "تمرير"),
    ("Left to right", "من اليسار إلى اليمين"),
    ("Right to left", "من اليمين إلى اليسار"),
    ("Highlight style", "نمط التمييز"),
    ("Quickstart guide", "دليل البدء السريع"),
    ("Invert page-turn buttons", "عكس أزرار تقليب الصفحات"),
    ("Refresh screen now", "تحديث الشاشة الآن"),
    ("Front light −", "إضاءة أمامية −"),
    ("Front light +", "إضاءة أمامية +"),
    ("Warmth −", "دفء −"),
    ("Warmth +", "دفء +"),
    ("Night pages", "صفحات ليلية"),
    ("Reading toolbar size", "حجم شريط القراءة"),
    ("Full screen refresh", "تحديث الشاشة بالكامل"),
    ("Lock page touch", "قفل لمس الصفحة"),
    ("Normal contrast", "تباين عادي"),
    ("Higher contrast", "تباين أعلى"),
    ("Crop", "اقتصاص"),
    ("Columns", "أعمدة"),
    ("Semi-auto crop", "اقتصاص شبه تلقائي"),
    ("Read text", "قراءة النص"),
    ("Reflow scan", "إعادة تدفق المسح"),
    ("Read timer", "مؤقت القراءة"),
    ("Reading statistics", "إحصاءات القراءة"),
    ("Import KOReader position", "استيراد موضع KOReader"),
    ("Book shortcuts", "اختصارات الكتب"),
    ("Selection dialog position", "موضع نافذة التحديد"),
    ("Long-press on text", "الضغط المطوّل على النص"),
    ("Document defaults", "الإعدادات الافتراضية للمستندات"),
    ("Navigation settings", "إعدادات التنقل"),
    ("Back and opening position", "الرجوع وموضع الفتح"),
    ("Notifications", "الإشعارات"),
    ("At the end of a book", "عند نهاية الكتاب"),
    ("Save reading data", "حفظ بيانات القراءة"),
    ("Book metadata location", "موقع بيانات الكتاب الوصفية"),
    ("Book metadata archive", "أرشيف بيانات الكتاب الوصفية"),
    ("Style tweaks", "تعديلات النمط"),
    ("Font size rendering", "طريقة عرض حجم الخط"),
    ("Interface palette", "لوحة ألوان الواجهة"),
    ("Screen orientation", "اتجاه الشاشة"),
    ("Reading status bar", "شريط حالة القراءة"),
    ("Menu activation", "تفعيل القائمة"),
    ("Recognize text", "التعرف على النص"),
    ("Saved marks", "العلامات المحفوظة"),
    ("Reading data", "بيانات القراءة"),
    ("Random page", "صفحة عشوائية"),
    ("Thumbnails", "صور مصغرة"),
    ("Add bookmark", "إضافة إشارة مرجعية"),
    ("Pin current location", "تثبيت الموضع الحالي"),
    ("Replace pinned location", "استبدال الموضع المثبت"),
    ("Go to pinned location", "الانتقال إلى الموضع المثبت"),
    ("Remove pinned location", "إزالة الموضع المثبت"),
    ("History", "السجل"),
    ("Matches", "النتائج المطابقة"),
    (
        "Tap a word to extend · Highlight to save · Copy text",
        "المس كلمة لتوسيع التحديد · ظلّل للحفظ · انسخ النص",
    ),
    (
        "Tap another word to extend",
        "المس كلمة أخرى لتوسيع التحديد",
    ),
    ("Favorites", "المفضلة"),
    ("Recently read", "المقروءة مؤخرًا"),
    ("Collections and reading lists", "المجموعات وقوائم القراءة"),
    ("Browse Documents", "تصفح المستندات"),
    ("Open previous document", "فتح المستند السابق"),
    ("Current book folder", "مجلد الكتاب الحالي"),
    ("Previous file in folder", "الملف السابق في المجلد"),
    ("Next file in folder", "الملف التالي في المجلد"),
    ("Authors", "المؤلفون"),
    ("Unknown author", "مؤلف غير معروف"),
    ("Find a document", "البحث عن مستند"),
    ("Folder order", "ترتيب المجلدات"),
    ("Library organization", "تنظيم المكتبة"),
    ("Move to archive", "نقل إلى الأرشيف"),
    ("Archive folder", "مجلد الأرشيف"),
    ("Books", "الكتب"),
    ("Book rating and review", "تقييم الكتاب ومراجعته"),
    ("Collection name", "اسم المجموعة"),
    ("Remove collection?", "إزالة المجموعة؟"),
    ("Past notifications", "الإشعارات السابقة"),
    ("Tap zones", "مناطق النقر"),
    ("Tap zone sizes", "أحجام مناطق النقر"),
    ("Defaults for new books", "الإعدادات الافتراضية للكتب الجديدة"),
    ("About reading guides", "حول إرشادات القراءة"),
    ("Annotation exchange", "تبادل التعليقات التوضيحية"),
    (
        "Import annotation transfer",
        "استيراد نقل التعليقات التوضيحية",
    ),
    ("Highlight list text", "نص قائمة التظليل"),
    ("Very long press interval", "مدة الضغط المطوّل جدًا"),
    ("Highlight prompt", "مطالبة التظليل"),
    ("Item maximum width", "الحد الأقصى لعرض العنصر"),
    ("Header battery status", "حالة البطارية في الرأس"),
    ("Status bar font", "خط شريط الحالة"),
    ("Custom footer text", "نص التذييل المخصص"),
    ("Custom text tokens", "رموز النص المخصص"),
    ("Status bar presets", "الإعدادات المسبقة لشريط الحالة"),
    ("Status bar preset", "الإعداد المسبق لشريط الحالة"),
    (
        "Delete status bar preset?",
        "حذف الإعداد المسبق لشريط الحالة؟",
    ),
    ("Name status bar preset", "تسمية الإعداد المسبق لشريط الحالة"),
    ("Custom hidden flows", "التدفقات المخفية المخصصة"),
    ("Scrolling", "التمرير"),
    ("Preset multiswipes", "الإيماءات المتعددة الجاهزة"),
    ("Custom multiswipes", "الإيماءات المتعددة المخصصة"),
    ("Record a multiswipe", "تسجيل إيماءة متعددة"),
    ("Multiswipe action", "إجراء الإيماءة المتعددة"),
    ("Remove multiswipe?", "إزالة الإيماءة المتعددة؟"),
    ("Gesture overview", "نظرة عامة على الإيماءات"),
    ("Clear recognized text?", "مسح النص المتعرّف عليه؟"),
    ("Preview restore", "معاينة الاستعادة"),
    ("KOReader annotations", "تعليقات KOReader التوضيحية"),
    ("KOReader reading position", "موضع القراءة في KOReader"),
    ("PDF annotations", "تعليقات PDF التوضيحية"),
    ("Export annotations", "تصدير التعليقات التوضيحية"),
    ("Selection HTML", "HTML التحديد"),
    ("Export settings", "إعدادات التصدير"),
    ("Export / import folder", "مجلد التصدير / الاستيراد"),
    ("Export folder", "مجلد التصدير"),
    ("Filename tokens", "رموز اسم الملف"),
    ("Page numbering", "ترقيم الصفحات"),
    ("Content zoom", "تكبير المحتوى"),
    ("Saved word spacing", "تباعد الكلمات المحفوظ"),
    ("Word spacing", "تباعد الكلمات"),
    ("Automatic page turns", "التقليب التلقائي للصفحات"),
    ("Corner hold pause", "مهلة الضغط على الزاوية"),
    ("Scroll activation delay", "مهلة تفعيل التمرير"),
    ("Horizontal overlap", "التداخل الأفقي"),
    ("Vertical overlap", "التداخل الرأسي"),
    ("Crop margin", "هامش الاقتصاص"),
    ("Left and right margins", "الهوامش اليمنى واليسرى"),
    ("Progress bar width", "عرض شريط التقدم"),
    ("Progress bar margins", "هوامش شريط التقدم"),
    ("Battery threshold", "حد البطارية"),
    ("Footer text size", "حجم نص التذييل"),
    ("Footer item height", "ارتفاع عنصر التذييل"),
    ("Footer bottom margin", "الهامش السفلي للتذييل"),
    ("Custom text repetitions", "تكرار النص المخصص"),
    ("Margin label size", "حجم تسمية الهامش"),
    ("Characters per page", "عدد الأحرف في الصفحة"),
    (
        "Page numbering defaults",
        "الإعدادات الافتراضية لترقيم الصفحات",
    ),
    ("Publisher page numbers", "أرقام صفحات الناشر"),
    ("Stable page number list", "قائمة أرقام الصفحات الثابتة"),
    ("Automatic scroll distance", "مسافة التمرير التلقائي"),
    ("Fixed-page pan", "تحريك الصفحة الثابتة"),
    ("Location history", "سجل المواضع"),
    ("Unlock PDF", "إلغاء قفل PDF"),
    ("Search contents", "البحث في المحتويات"),
    ("Contents settings", "إعدادات المحتويات"),
    ("Custom contents", "محتويات مخصصة"),
    ("Edit chapters", "تحرير الفصول"),
    ("Choose a bookmark", "اختيار إشارة مرجعية"),
    ("Chapter title", "عنوان الفصل"),
    ("Generated outline", "مخطط تم إنشاؤه"),
    ("Links on this page", "الروابط في هذه الصفحة"),
    ("Footnote popup font size", "حجم خط نافذة الحاشية"),
    ("Text settings", "إعدادات النص"),
    ("Default render mode", "وضع العرض الافتراضي"),
    ("Hyphenation defaults", "الإعدادات الافتراضية لوصل الكلمات"),
    ("Hyphenation limits", "حدود وصل الكلمات"),
    ("Spacing between paragraphs", "المسافة بين الفقرات"),
    ("Footnote options", "خيارات الحواشي"),
    ("Style tweak", "تعديل النمط"),
    ("Images", "الصور"),
    ("Tables", "الجداول"),
    ("Pseudo-elements", "العناصر الزائفة"),
    ("List items", "عناصر القائمة"),
    ("Normal line height", "ارتفاع السطر العادي"),
    ("In-page footnote size", "حجم الحاشية داخل الصفحة"),
    ("Default footnote size", "حجم الحاشية الافتراضي"),
    ("Import CSS", "استيراد CSS"),
    ("Review CSS", "مراجعة CSS"),
    ("Book CSS", "CSS الكتاب"),
    ("Clear book CSS?", "مسح CSS الكتاب؟"),
    ("Opening file path", "مسار فتح الملف"),
    ("Opening folder path", "مسار فتح المجلد"),
    ("Closing file path", "مسار إغلاق الملف"),
    ("Name reading profile", "تسمية ملف القراءة"),
    ("Reading profile", "ملف القراءة"),
    ("Included settings", "الإعدادات المضمنة"),
    ("Saved profile values", "القيم المحفوظة للملف"),
    ("Saved page margins", "هوامش الصفحة المحفوظة"),
    ("Saved font rendering", "عرض الخط المحفوظ"),
    ("Saved book rendering", "عرض الكتاب المحفوظ"),
    ("Search settings", "إعدادات البحث"),
    ("Find a setting", "البحث عن إعداد"),
    ("Settings results", "نتائج الإعدادات"),
    ("Recent searches", "عمليات البحث الأخيرة"),
    ("Find bookmarks", "البحث عن الإشارات المرجعية"),
    ("Bookmark search results", "نتائج البحث عن الإشارات المرجعية"),
    ("Remove highlight?", "إزالة التظليل؟"),
    ("Chapter navigation", "التنقل بين الفصول"),
    ("Edit note", "تحرير الملاحظة"),
    ("Online lookup", "البحث عبر الإنترنت"),
    ("Online lookup history", "سجل البحث عبر الإنترنت"),
    ("Dictionary history", "سجل القاموس"),
    ("Vocabulary", "المفردات"),
    ("Word review", "مراجعة الكلمات"),
    ("Reading context", "سياق القراءة"),
    ("Vocabulary options", "خيارات المفردات"),
    ("Vocabulary books", "كتب المفردات"),
    ("Find a saved word", "البحث عن كلمة محفوظة"),
    ("Dictionaries", "القواميس"),
    ("Dictionary settings", "إعدادات القاموس"),
    ("Dictionary downloads", "تنزيلات القاموس"),
    ("Dictionary details", "تفاصيل القاموس"),
    ("Available dictionaries", "القواميس المتاحة"),
    ("Filter dictionaries", "تصفية القواميس"),
    ("All", "الكل"),
    ("Same-language", "بنفس اللغة"),
    ("Bilingual", "ثنائي اللغة"),
    ("Language pair", "زوج اللغات"),
    ("Entries", "المداخل"),
    ("License", "الترخيص"),
    ("License information", "معلومات الترخيص"),
    ("Package source", "مصدر الحزمة"),
    ("Catalogue source", "مصدر الفهرس"),
    ("Installed", "مثبت"),
    ("Download and install", "تنزيل وتثبيت"),
    ("entries", "مداخل"),
    ("dictionary", "قاموس"),
    ("dictionaries", "قواميس"),
    ("Language unavailable", "اللغة غير متاحة"),
    ("Dictionary unavailable", "القاموس غير متاح"),
    ("Available in dictionary lookup", "متاح في البحث بالقاموس"),
    ("OCR language packs", "حزم لغات OCR"),
    ("OCR language details", "تفاصيل لغة OCR"),
    ("All books", "جميع الكتب"),
    ("Apply on book closing", "التطبيق عند إغلاق الكتاب"),
    ("Apply on Reader start", "التطبيق عند بدء Reader"),
    ("Apply on book opening", "التطبيق عند فتح الكتاب"),
    ("Archived book", "الكتاب المؤرشف"),
    ("Archived books", "الكتب المؤرشفة"),
    ("Back in Reader", "العودة إلى Reader"),
    ("Back in file browser", "العودة إلى متصفح الملفات"),
    ("Back to exit", "الرجوع للخروج"),
    ("Book description", "وصف الكتاب"),
    ("Book information", "معلومات الكتاب"),
    ("Book reading sessions", "جلسات قراءة الكتاب"),
    ("Book statistics", "إحصاءات الكتاب"),
    ("Bookmark browser", "متصفح الإشارات المرجعية"),
    ("Bookmark filters", "تصفية الإشارات المرجعية"),
    ("Bookmark font size", "حجم خط الإشارة المرجعية"),
    ("Bookmark sources", "مصادر الإشارات المرجعية"),
    ("Books by day", "الكتب حسب اليوم"),
    ("Books by month", "الكتب حسب الشهر"),
    ("Books by week", "الكتب حسب الأسبوع"),
    ("Books per calendar day", "الكتب لكل يوم تقويمي"),
    ("Books read", "الكتب المقروءة"),
    ("Books read that day", "الكتب التي قُرئت في ذلك اليوم"),
    ("Books with matches", "الكتب التي تحتوي على نتائج"),
    ("Browse folder", "تصفح المجلد"),
    ("Button layout preview", "معاينة تخطيط الأزرار"),
    ("Calendar week starts", "بداية أسبوع التقويم"),
    ("Choose a book", "اختر كتابًا"),
    ("Choose a statistics database", "اختر قاعدة بيانات الإحصاءات"),
    ("Choose a book or folder", "اختر كتابًا أو مجلدًا"),
    ("Choose a folder", "اختر مجلدًا"),
    ("Choose a keyword", "اختر كلمة مفتاحية"),
    ("Choose a language", "اختر لغة"),
    ("Choose a series", "اختر سلسلة"),
    ("Choose an author", "اختر مؤلفًا"),
    ("Choose books", "اختر كتبًا"),
    ("Choose collections", "اختر مجموعات"),
    ("Choose marks", "اختر علامات"),
    ("Choose notes", "اختر ملاحظات"),
    ("Closing book metadata", "بيانات الكتاب الوصفية عند الإغلاق"),
    ("Closing collections", "المجموعات عند الإغلاق"),
    ("Closing conditions", "شروط الإغلاق"),
    ("Closing orientations", "اتجاهات عند الإغلاق"),
    ("Closing time window", "نافذة وقت الإغلاق"),
    ("Confirm statistics reset", "تأكيد إعادة ضبط الإحصاءات"),
    ("Customize buttons", "تخصيص الأزرار"),
    ("Daily reading history", "سجل القراءة اليومي"),
    ("Default language", "اللغة الافتراضية"),
    ("Delete dictionary preset?", "حذف الإعداد المسبق للقاموس؟"),
    ("Dictionary preset", "الإعداد المسبق للقاموس"),
    ("Dictionary presets", "الإعدادات المسبقة للقاموس"),
    ("Enter hour", "أدخل الساعة"),
    ("Enter minute", "أدخل الدقيقة"),
    ("Entry font size", "حجم خط المدخل"),
    ("Execution delay", "تأخير التنفيذ"),
    ("Export format", "تنسيق التصدير"),
    ("Export highlight colors", "تصدير ألوان التظليل"),
    ("Export highlights", "تصدير التظليلات"),
    ("Export options", "خيارات التصدير"),
    ("Exporting highlights", "تصدير التظليلات"),
    ("Fallback language", "لغة احتياطية"),
    ("Find saved marks", "البحث عن العلامات المحفوظة"),
    ("Fingerprint metadata", "بيانات البصمة الوصفية"),
    ("Folder shortcut action", "إجراء اختصار المجلد"),
    ("Front light", "الإضاءة الأمامية"),
    ("Gray highlight opacity", "عتامة التظليل الرمادي"),
    ("Gray selection opacity", "عتامة التحديد الرمادي"),
    ("Highlight color filter", "مرشح لون التظليل"),
    ("Highlight line height", "ارتفاع سطر التظليل"),
    ("Import KOReader statistics", "استيراد إحصاءات KOReader"),
    ("Letters after the break", "الأحرف بعد الفاصل"),
    ("Letters before the break", "الأحرف قبل الفاصل"),
    ("Line intensity", "شدة الخط"),
    ("Line thickness", "سماكة الخط"),
    ("Lookup language", "لغة البحث"),
    ("Main language", "اللغة الرئيسية"),
    ("Margin from the edges", "الهامش من الحواف"),
    (
        "Max lines per bookmark",
        "الحد الأقصى للأسطر لكل إشارة مرجعية",
    ),
    ("Max lines per result", "الحد الأقصى للأسطر لكل نتيجة"),
    ("Maximum", "الحد الأقصى"),
    ("Maximum buttons in row", "الحد الأقصى للأزرار في الصف"),
    ("Minimum", "الحد الأدنى"),
    ("Move guides inward", "تحريك الإرشادات إلى الداخل"),
    ("Multiple-book filename", "اسم ملف متعدد الكتب"),
    ("Name dictionary preset", "تسمية الإعداد المسبق للقاموس"),
    ("Open last-read book", "فتح آخر كتاب تمت قراءته"),
    ("Opening book metadata", "بيانات الكتاب الوصفية عند الفتح"),
    ("Opening collections", "المجموعات عند الفتح"),
    ("Opening orientations", "الاتجاهات عند الفتح"),
    ("Opening time window", "نافذة وقت الفتح"),
    ("Reading by day", "القراءة حسب اليوم"),
    ("Reading calendar", "تقويم القراءة"),
    ("Reading timeline", "الخط الزمني للقراءة"),
    ("Remove marks", "إزالة العلامات"),
    ("Remove note", "إزالة الملاحظة"),
    ("Remove notes", "إزالة الملاحظات"),
    ("Reset reading statistics", "إعادة ضبط إحصاءات القراءة"),
    ("Restore default layout?", "استعادة التخطيط الافتراضي؟"),
    ("Results per page", "النتائج لكل صفحة"),
    ("Rows per page", "الصفوف لكل صفحة"),
    ("Saved mark", "العلامة المحفوظة"),
    ("Single-book filename", "اسم ملف كتاب واحد"),
    ("Sort and toggle buttons", "أزرار الفرز والتبديل"),
    ("Source language", "اللغة المصدر"),
    ("Statistics by book", "الإحصاءات حسب الكتاب"),
    ("Statistics settings", "إعدادات الإحصاءات"),
    ("Time range", "النطاق الزمني"),
    ("Unavailable dictionaries", "القواميس غير المتاحة"),
    ("Update dictionary preset?", "تحديث الإعداد المسبق للقاموس؟"),
    ("Warmth", "الدفء"),
    ("Wikipedia topic", "موضوع ويكيبيديا"),
    ("Words in context", "كلمات في السياق"),
    ("Add multiswipe action", "إضافة إجراء لإيماءة متعددة"),
    ("Book map settings", "إعدادات خريطة الكتاب"),
    ("Choose gesture action", "اختر إجراء الإيماءة"),
    ("Delete PDF highlights?", "حذف تظليلات PDF؟"),
    ("Double-tap interval", "مدة النقر المزدوج"),
    ("Duration format", "تنسيق المدة"),
    ("Edit multiswipe action", "تحرير إجراء الإيماءة المتعددة"),
    ("Font test", "اختبار الخط"),
    (
        "Gesture QuickMenu options",
        "خيارات القائمة السريعة للإيماءات",
    ),
    ("Gesture action behavior", "سلوك إجراء الإيماءة"),
    (
        "Gesture QuickMenu position",
        "موضع القائمة السريعة للإيماءات",
    ),
    ("Gesture sequence action", "إجراء تسلسل الإيماءات"),
    ("Import vocabulary", "استيراد المفردات"),
    ("Keyboard tap interval", "مدة النقر على لوحة المفاتيح"),
    ("Library layout", "تخطيط المكتبة"),
    ("Long-press interval", "مدة الضغط المطوّل"),
    (
        "CJK selection look-ahead",
        "امتداد المعاينة لاختيار نصوص CJK",
    ),
    ("Monospace font scaling", "مقياس الخط أحادي المسافة"),
    (
        "Multiswipe action sequence",
        "تسلسل إجراءات الإيماءة المتعددة",
    ),
    ("Multiswipe action behavior", "سلوك إجراء الإيماءة المتعددة"),
    ("Pages to turn", "عدد الصفحات للتقليب"),
    ("Panel zoom", "تكبير اللوحة"),
    ("Profile actions", "إجراءات الملف"),
    ("Profile rotation modes", "أوضاع تدوير الملف"),
    ("Quick menu options", "خيارات القائمة السريعة"),
    ("Quick menu position", "موضع القائمة السريعة"),
    ("Rename gesture action", "إعادة تسمية إجراء الإيماءة"),
    (
        "Rename quick menu action",
        "إعادة تسمية إجراء القائمة السريعة",
    ),
    ("Saved profile font", "خط الملف المحفوظ"),
    ("Saved fixed-page zoom", "تكبير الصفحة الثابتة المحفوظ"),
    ("Scan white level", "مستوى بياض المسح"),
    ("Swipe interval", "مدة التمرير"),
    ("Tap interval", "مدة النقر"),
    ("Two-finger tap duration", "مدة النقر بإصبعين"),
    ("Wikipedia article folder", "مجلد مقالات ويكيبيديا"),
    ("Write PDF highlights?", "كتابة تظليلات PDF؟"),
    ("Zoom factor", "عامل التكبير"),
];

// Arabic labels for fixed reading settings. Keep these categories separate so
// menu search can map each localized row back to its exact English label.
const ARABIC_TEXT_STYLE_LABELS: &[(&str, &str)] = &[
    ("Font weight", "سماكة الخط"),
    ("Font contrast", "تباين الخط"),
    ("Alignment", "المحاذاة"),
    ("Hyphenation", "تقسيم الكلمات"),
    ("Custom rules", "قواعد مخصصة"),
    ("Publisher", "الناشر"),
    ("Start", "بداية السطر"),
    ("Center", "توسيط"),
    ("Justify", "ضبط النص"),
    ("Automatic", "تلقائي"),
    ("Algorithmic", "خوارزمي"),
    ("Authored", "محدد من الناشر"),
    ("Off", "إيقاف"),
    ("On", "تشغيل"),
    ("Use publisher fonts", "استخدام خطوط الناشر"),
    ("Use selected font", "استخدام الخط المحدد"),
    ("Reset text settings", "إعادة ضبط إعدادات النص"),
];

const ARABIC_VIEW_LAYOUT_LABELS: &[(&str, &str)] = &[
    ("Reading mode", "وضع القراءة"),
    ("Page gap", "الفجوة بين الصفحات"),
    ("Page layout", "تخطيط الصفحة"),
    ("Page overlap", "تداخل الصفحات"),
    ("Overlap marker", "علامة التداخل"),
    ("Reading direction", "اتجاه القراءة"),
    ("Reading profiles", "ملفات تعريف القراءة"),
    ("Page turns", "تقليب الصفحات"),
    ("Scroll", "تمرير"),
    ("One page", "صفحة واحدة"),
    ("Two pages", "صفحتان"),
    ("Off", "إيقاف"),
    ("On", "تشغيل"),
    ("No indicator", "بلا مؤشر"),
    ("Gray out", "تظليل"),
    ("Arrow", "سهم"),
    ("Solid line", "خط متصل"),
    ("Dashed line", "خط متقطع"),
    ("Left to right", "من اليسار إلى اليمين"),
    ("Right to left", "من اليمين إلى اليسار"),
    ("Profiles", "ملفات التعريف"),
];

const ARABIC_TEXT_LAYOUT_LABELS: &[(&str, &str)] = &[
    ("Render mode", "وضع العرض"),
    ("New-book mode", "وضع الكتب الجديدة"),
    ("Pages · single view here", "الصفحات · عرض صفحة واحدة هنا"),
    ("Pages", "الصفحات"),
    ("One page", "صفحة واحدة"),
    ("Two pages", "صفحتان"),
    ("Line spacing", "تباعد الأسطر"),
    ("Set value", "تعيين القيمة"),
    ("Page overlap", "تداخل الصفحات"),
    ("Overlap marker", "علامة التداخل"),
    ("On", "تشغيل"),
    ("Off", "إيقاف"),
    ("No indicator", "بلا مؤشر"),
    ("Gray out", "تظليل"),
    ("Arrow", "سهم"),
    ("Solid line", "خط متصل"),
    ("Dashed line", "خط متقطع"),
    ("Less", "أقل"),
    ("More", "أكثر"),
    ("Legacy", "قديم"),
    ("Flat", "مسطح"),
    ("Book", "كتاب"),
];

const ARABIC_OTHER_BOTTOM_LABELS: &[(&str, &str)] = &[
    ("Font size", "حجم الخط"),
    ("Smaller text", "تصغير النص"),
    ("Larger text", "تكبير النص"),
    ("More", "المزيد"),
    ("Reading mode", "وضع القراءة"),
    ("Page turns", "تقليب الصفحات"),
    ("Scroll", "تمرير"),
    ("Reading font", "خط القراءة"),
    ("Text settings", "إعدادات النص"),
    ("Profiles", "ملفات التعريف"),
    ("Top and bottom", "الأعلى والأسفل"),
    ("L/R preset", "إعداد اليسار واليمين"),
    ("L/R margins", "هوامش اليسار واليمين"),
    ("Top presets", "إعدادات الهامش العلوي"),
    ("Bottom presets", "إعدادات الهامش السفلي"),
    ("Independent", "مستقل"),
    ("Linked", "مرتبط"),
    ("Reset margins", "إعادة ضبط الهوامش"),
    ("Set", "تعيين"),
    ("Word spacing", "تباعد الكلمات"),
    ("Small", "صغير"),
    ("Medium", "متوسط"),
    ("Large", "كبير"),
    ("Letter spacing", "تباعد الأحرف"),
    ("Tight", "ضيق"),
    ("Normal", "عادي"),
    ("Wide", "واسع"),
    ("Wider", "أوسع"),
    ("Word expansion", "تمديد المسافة بين الكلمات"),
    ("None", "بلا"),
    ("Some", "قليل"),
    ("Style tweaks", "تعديلات النمط"),
    ("Open", "فتح"),
    (
        "Base stylesheet (hold for default)",
        "ورقة الأنماط الأساسية (اضغط مطولًا للافتراضي)",
    ),
    ("Auto", "تلقائي"),
    ("Traditional", "تقليدي"),
    ("Publisher CSS", "CSS الناشر"),
    ("Off", "إيقاف"),
    ("On", "تشغيل"),
    ("Embedded fonts", "الخطوط المضمنة"),
    ("Details", "التفاصيل"),
    ("Zoom (dpi)", "التكبير (dpi)"),
    ("Custom zoom", "تكبير مخصص"),
    ("Set value", "تعيين القيمة"),
    ("Font kerning", "تقارب الحروف"),
    ("Fast", "سريع"),
    ("Good", "جيد"),
    ("Best", "الأفضل"),
    ("Font hinting", "تلميح الخط"),
    ("Native", "أصلي"),
    ("Image scaling", "تحجيم الصور"),
    ("Night images", "صور ليلية"),
    ("Original", "الأصلية"),
    ("Inverted", "معكوسة"),
    ("Fit", "ملاءمة"),
    ("Fit page", "ملاءمة الصفحة"),
    ("Fit width", "ملاءمة العرض"),
    ("Fit height", "ملاءمة الارتفاع"),
    ("Zoom factor", "عامل التكبير"),
    ("Fine", "دقيق"),
    ("Zoom to", "تكبير إلى"),
    ("Page", "صفحة"),
    ("Content", "المحتوى"),
    ("Manual", "يدوي"),
    ("Full", "كامل"),
    ("Width", "العرض"),
    ("Height", "الارتفاع"),
    ("Zoom", "تكبير"),
    ("Columns", "أعمدة"),
    ("Rows", "صفوف"),
    ("Custom", "مخصص"),
    ("Rotation", "التدوير"),
    ("Image dithering", "تنقيط الصورة"),
    ("Contrast", "التباين"),
    ("Fine contrast", "ضبط دقيق للتباين"),
    ("Adaptive", "تكيفي"),
    ("Normal contrast", "تباين عادي"),
    ("Higher contrast", "تباين أعلى"),
    ("Scan white level", "مستوى الأبيض للمسح"),
    ("Low", "منخفض"),
    ("High", "مرتفع"),
    ("Auto straighten", "استقامة تلقائية"),
    ("Text selection", "تحديد النص"),
    ("Embedded first", "تقديم النص المضمن"),
    ("Force OCR", "فرض OCR"),
    ("Decrease 1°", "خفض 1°"),
    ("Increase 1°", "زيادة 1°"),
    ("Crop", "اقتصاص"),
    ("Semi-auto crop", "اقتصاص شبه تلقائي"),
    ("Recognize text", "التعرف على النص"),
    ("Read text", "قراءة النص"),
    ("Reflow scan", "إعادة تدفق المسح"),
];

const ARABIC_OTHER_BOTTOM_PREFIXES: &[(&str, &str)] = &[
    ("Size · ", "الحجم · "),
    ("Left · ", "اليسار · "),
    ("Right · ", "اليمين · "),
    ("Top · ", "الأعلى · "),
    ("Bottom · ", "الأسفل · "),
    ("Legacy: ", "قديم: "),
    ("Fine tune · ", "ضبط دقيق · "),
    ("CJK width · ", "عرض CJK · "),
    ("Fine · ", "دقيق · "),
    ("Limit · ", "الحد · "),
    ("Margin · ", "الهامش · "),
];

const ARABIC_READING_FONT_LABELS: &[(&str, &str)] = &[
    ("Device fonts", "خطوط الجهاز"),
    ("Add more fonts", "إضافة خطوط أخرى"),
    (
        "Copy fonts to reader/data/fonts or a subfolder",
        "انسخ الخطوط إلى reader/data/fonts أو مجلد فرعي",
    ),
    ("Preview unavailable", "المعاينة غير متاحة"),
    ("Selected", "محدد"),
    ("Embedded fonts", "الخطوط المضمنة"),
    (
        "Checking the book’s font families…",
        "جارٍ فحص عائلات الخطوط في الكتاب…",
    ),
    ("Usage in the whole book", "الاستخدام في الكتاب كله"),
    (
        "Usage checked in the current chapter",
        "تم فحص الاستخدام في الفصل الحالي",
    ),
    (
        "Embedded fonts are off for this layout",
        "الخطوط المضمنة معطلة في هذا التخطيط",
    ),
    (
        "No supported bundled fonts found",
        "لم يُعثر على خطوط مرفقة مدعومة",
    ),
    ("Used", "مستخدم"),
    ("Not used", "غير مستخدم"),
    ("Usage unchecked", "لم يُفحص الاستخدام"),
    ("Previous", "السابق"),
    ("Next", "التالي"),
    ("Done", "تم"),
    ("Additional fallback fonts", "خطوط احتياطية إضافية"),
    ("Adjust fallback font sizes", "ضبط أحجام الخطوط الاحتياطية"),
    (
        "Check script coverage and glyph shape",
        "فحص دعم نظام الكتابة وشكل الحروف",
    ),
    ("Fallback", "احتياطي"),
    ("Fallback font", "خط احتياطي"),
    ("Font menu preferences", "تفضيلات قائمة الخطوط"),
    ("Font roles", "أدوار الخطوط"),
    ("Font test", "اختبار الخطوط"),
    ("Ignore publisher font names", "تجاهل أسماء خطوط الناشر"),
    ("Monospace font scaling", "تحجيم الخط أحادي المسافة"),
    ("Off", "إيقاف"),
    ("Off · alphabetical", "إيقاف · أبجديًا"),
    ("On", "تشغيل"),
    (
        "On · match lowercase x-height",
        "تشغيل · مطابقة ارتفاع الحروف الصغيرة",
    ),
    (
        "On · use generic family choices",
        "تشغيل · استخدام خيارات العائلة العامة",
    ),
    (
        "Show font names in their own face",
        "عرض أسماء الخطوط بشكلها الخاص",
    ),
    ("Sort by recently selected", "الترتيب حسب الأحدث اختيارًا"),
    (
        "Tap to add or remove. Selected order sets priority.",
        "المس لإضافة أو إزالة. ترتيب الاختيار يحدد الأولوية.",
    ),
    ("Tap to choose the next font", "المس لاختيار الخط التالي"),
    (
        "Use additional fallback fonts",
        "استخدام خطوط احتياطية إضافية",
    ),
    (
        "Used for characters the book's font lacks",
        "تُستخدم للحروف غير الموجودة في خط الكتاب",
    ),
];

const ARABIC_BOTTOM_TYPOGRAPHY_LABELS: &[(&str, &str)] = &[
    ("Open a reflowable EPUB", "افتح EPUB قابلًا لإعادة التدفق"),
    (
        "Requires a horizontal left-to-right EPUB",
        "يتطلب EPUB أفقيًا من اليسار إلى اليمين",
    ),
    ("Requires one-page reading", "يتطلب القراءة بصفحة واحدة"),
    ("Turn on Publisher CSS", "تشغيل CSS الناشر"),
    ("No embedded fonts found", "لم يُعثر على خطوط مضمنة"),
    (
        "Open a reflowable book first",
        "افتح كتابًا قابلًا لإعادة التدفق أولًا",
    ),
    ("Enable style tweaks", "تفعيل تعديلات الأنماط"),
    ("On for this book", "تشغيل لهذا الكتاب"),
    (
        "Off; choices and CSS retained",
        "إيقاف؛ مع الاحتفاظ بالاختيارات وCSS",
    ),
    ("Edit book CSS", "تحرير CSS الكتاب"),
    (
        "Supported CSS only; review before applying",
        "CSS المدعوم فقط؛ راجعه قبل التطبيق",
    ),
    ("Import book CSS", "استيراد CSS الكتاب"),
    (
        "Copy a .css file to reader/data/style-tweaks",
        "انسخ ملف .css إلى reader/data/style-tweaks",
    ),
    ("Book CSS", "CSS الكتاب"),
    ("On", "تشغيل"),
    ("Off; text retained", "إيقاف؛ مع الاحتفاظ بالنص"),
    ("Clear book CSS", "مسح CSS الكتاب"),
    ("Saved settings preserved", "تم الاحتفاظ بالإعدادات المحفوظة"),
    (
        "Unavailable tweaks retained",
        "تم الاحتفاظ بالتعديلات غير المتاحة",
    ),
    ("Links", "الروابط"),
    ("Spacing between paragraphs", "التباعد بين الفقرات"),
    ("Use book spacing", "استخدام تباعد الكتاب"),
    ("Full", "كامل"),
    ("Half", "نصف"),
    ("None", "بلا"),
    ("Images", "الصور"),
    ("Tables", "الجداول"),
    ("Pseudo-elements", "العناصر الزائفة"),
    ("List items", "عناصر القائمة"),
    ("Normal line height", "ارتفاع السطر العادي"),
    ("In-page footnote size", "حجم الحاشية داخل الصفحة"),
    ("More footnote options", "مزيد من خيارات الحواشي"),
    ("Supported reflow styles", "أنماط إعادة التدفق المدعومة"),
    (
        "Margins, hiding, floats, arbitrary selectors and vendor hints are not supported.",
        "لا تدعم الهوامش أو الإخفاء أو العناصر العائمة أو المحددات العامة أو تلميحات المورد.",
    ),
    (
        "When notes appear in the page",
        "عند ظهور الحواشي في الصفحة",
    ),
    (
        "Horizontal reading with marked notes in the same chapter",
        "القراءة الأفقية مع حواشٍ معلّمة في الفصل نفسه",
    ),
    ("Reader settings still apply", "تظل إعدادات Reader سارية"),
    (
        "Explicit alignment, font override and line spacing remain independent controls.",
        "تظل المحاذاة المحددة وتجاوز الخط وتباعد الأسطر عناصر تحكم مستقلة.",
    ),
    ("Use default", "استخدام الافتراضي"),
    ("Selected", "محدد"),
    (
        "Inherit future all-books changes",
        "وراثة التغييرات المستقبلية لكل الكتب",
    ),
    ("Override the default", "تجاوز الافتراضي"),
    ("Off for this book", "إيقاف لهذا الكتاب"),
    ("Stop using on all books", "إيقاف الاستخدام في كل الكتب"),
    ("Use on all books", "الاستخدام في كل الكتب"),
    (
        "Apply to eligible books that use the default",
        "تطبيقه على الكتب المؤهلة التي تستخدم الافتراضي",
    ),
    (
        "Existing books inherit unless they override it",
        "ترثه الكتب الموجودة ما لم تتجاوزه",
    ),
    (
        "Review a book-specific copy; original file stays unchanged",
        "راجع نسخة خاصة بالكتاب؛ يظل الملف الأصلي دون تغيير",
    ),
    ("No CSS files found", "لم يُعثر على ملفات CSS"),
    (
        "Copy UTF-8 CSS files to reader/data/style-tweaks",
        "انسخ ملفات CSS بترميز UTF-8 إلى reader/data/style-tweaks",
    ),
    (
        "Add a named tweak with all-books defaults and per-book overrides",
        "إضافة تعديل مسمّى بإعدادات افتراضية لكل الكتب وتجاوزات لكل كتاب",
    ),
    (
        "Adds a reusable entry with all-books and per-book controls",
        "يضيف عنصرًا قابلًا لإعادة الاستخدام مع عناصر تحكم لكل الكتب ولكل كتاب",
    ),
    ("Base sheet", "ورقة الأنماط الأساسية"),
    (
        "Clears this book's own base stylesheet",
        "يمسح ورقة الأنماط الأساسية الخاصة بهذا الكتاب",
    ),
    (
        "Import reusable CSS tweak",
        "استيراد تعديل CSS قابل لإعادة الاستخدام",
    ),
    ("Reusable CSS tweak", "تعديل CSS قابل لإعادة الاستخدام"),
    ("Reusable CSS tweaks", "تعديلات CSS قابلة لإعادة الاستخدام"),
    (
        "Tap a tweak to set its all-books default or this book's override",
        "المس تعديلًا لتعيين افتراضيته لكل الكتب أو تجاوزه لهذا الكتاب",
    ),
    (
        "Use built-in base stylesheet",
        "استخدام ورقة الأنماط الأساسية المضمنة",
    ),
    (
        "Replaces the built-in base stylesheet for this book",
        "يستبدل ورقة الأنماط الأساسية المضمنة لهذا الكتاب",
    ),
];

const ARABIC_FOOTER_SETTINGS_TITLES: &[(&str, &str)] = &[
    ("Wi-Fi status", "حالة الواي فاي"),
    ("Status bar presets", "إعدادات شريط الحالة المسبقة"),
    ("Item font", "خط العنصر"),
    ("Status text", "نص الحالة"),
    ("Item font size", "حجم خط العنصر"),
    ("Container height", "ارتفاع الحاوية"),
    ("Container bottom margin", "الهامش السفلي للحاوية"),
    ("Bold text", "نص عريض"),
    ("Progress bar", "شريط التقدم"),
    ("Progress bar position", "موضع شريط التقدم"),
    ("Progress bar thickness", "سماكة شريط التقدم"),
    ("Progress bar minimum width", "الحد الأدنى لعرض شريط التقدم"),
    (
        "Lock progress bar width at minimum",
        "تثبيت عرض شريط التقدم عند الحد الأدنى",
    ),
    ("Progress bar margins", "هوامش شريط التقدم"),
    ("Show initial position marker", "إظهار علامة الموضع الأولي"),
    ("Status item separator", "الفاصل بين عناصر الحالة"),
    ("Show footer separator", "إظهار فاصل التذييل"),
    ("Status item symbols", "رموز عناصر الحالة"),
    (
        "Pages left includes current page",
        "الصفحات المتبقية تشمل الصفحة الحالية",
    ),
    ("Progress percentage digits", "منازل نسبة التقدم"),
    ("Footer alignment", "محاذاة التذييل"),
    ("Top status header", "رأس الحالة العلوي"),
    ("About the top status header", "حول رأس الحالة العلوي"),
    ("Refresh header automatically", "تحديث الرأس تلقائيًا"),
    ("Header book title", "عنوان الكتاب في الرأس"),
    ("Header book author", "مؤلف الكتاب في الرأس"),
    ("Header current time", "الوقت الحالي في الرأس"),
    ("Header current page", "الصفحة الحالية في الرأس"),
    ("Header total pages", "إجمالي الصفحات في الرأس"),
    ("Header progress percentage", "نسبة التقدم في الرأس"),
    ("Header chapter marks", "علامات الفصول في الرأس"),
    ("Header battery status", "حالة البطارية في الرأس"),
    ("Header font size", "حجم خط الرأس"),
    ("Cycle custom items", "تدوير العناصر المخصصة"),
    ("Show items together", "إظهار العناصر معًا"),
    ("Overlap status bar", "تراكب شريط الحالة"),
    ("Chapter markers", "علامات الفصول"),
    ("Chapter marker thickness", "سماكة علامة الفصل"),
    ("Lock status bar taps", "قفل النقر على شريط الحالة"),
    (
        "Hold status bar to skim",
        "اضغط مطولًا على شريط الحالة للاستعراض",
    ),
    ("Item maximum width", "الحد الأقصى لعرض العنصر"),
    ("Visible status items", "عناصر الحالة الظاهرة"),
    ("Memory usage", "استخدام الذاكرة"),
    ("Auto refresh items", "تحديث العناصر تلقائيًا"),
    ("Hide inactive items", "إخفاء العناصر غير النشطة"),
    ("Hide battery when above", "إخفاء البطارية عند تجاوز النسبة"),
    ("Custom text", "نص مخصص"),
    ("Edit custom text", "تحرير النص المخصص"),
    ("Number of repetitions", "عدد مرات التكرار"),
    ("Custom text tokens", "رموز النص المخصص"),
    ("Status item order", "ترتيب عناصر الحالة"),
    (
        "Time estimate in combined status",
        "تقدير الوقت في الحالة المجمعة",
    ),
    ("12-hour clock", "ساعة بنظام 12 ساعة"),
];

const ARABIC_FOOTER_SETTINGS_STATUSES: &[(&str, &str)] = &[
    ("On", "تشغيل"),
    ("Off", "إيقاف"),
    ("Combined", "مجمّع"),
    ("Page numbers", "أرقام الصفحات"),
    ("Book progress", "تقدم الكتاب"),
    ("Chapter and page", "الفصل والصفحة"),
    ("Chapter pages left", "الصفحات المتبقية في الفصل"),
    ("Chapter time left", "الوقت المتبقي في الفصل"),
    ("Book time left", "الوقت المتبقي في الكتاب"),
    ("Custom items", "عناصر مخصصة"),
    ("Minimal", "مقتصد"),
    ("Whole book", "الكتاب كاملًا"),
    ("Current chapter", "الفصل الحالي"),
    ("Above status text", "فوق نص الحالة"),
    ("Alongside status text", "بجانب نص الحالة"),
    ("Below status text", "أسفل نص الحالة"),
    ("Thin", "رفيع"),
    ("Medium", "متوسط"),
    ("Thick", "سميك"),
    ("Left", "يسار"),
    ("Center", "وسط"),
    ("Right", "يمين"),
    ("Hyphen (-)", "شرطة (-)"),
    ("Vertical bar (|)", "خط عمودي (|)"),
    ("Bullet (•)", "رمز تعداد (•)"),
    ("Dot (·)", "نقطة (·)"),
    ("No separator", "بلا فاصل"),
    ("Icons", "أيقونات"),
    ("Letters", "حروف"),
    ("Compact", "مضغوط"),
    ("0 decimal places", "0 منازل عشرية"),
    ("1 decimal place", "1 منزلة عشرية"),
    ("2 decimal places", "2 منزلتان عشريتان"),
    ("Chapter", "فصل"),
    ("Book", "كتاب"),
    (
        "Tap the status bar to show one selected item at a time",
        "انقر شريط الحالة لإظهار عنصر محدد واحد في كل مرة",
    ),
    (
        "Book author, book title, and chapter title",
        "مؤلف الكتاب وعنوان الكتاب وعنوان الفصل",
    ),
    (
        "On · When items share one line with no alongside track",
        "تشغيل · عندما تتشارك العناصر سطرًا واحدًا دون مسار جانبي",
    ),
    (
        "Off · Fill the space between arranged items",
        "إيقاف · املأ المساحة بين العناصر المرتبة",
    ),
    (
        "Show supported book, page, time and battery values",
        "إظهار قيم الكتاب والصفحة والوقت والبطارية المدعومة",
    ),
];

const ARABIC_NAVIGATION_LABELS: &[(&str, &str)] = &[
    (
        "Review annotation transfer",
        "مراجعة نقل التعليقات التوضيحية",
    ),
    ("Contents", "المحتويات"),
    ("Bookmarks", "الإشارات المرجعية"),
    ("Contents settings", "إعدادات المحتويات"),
    ("Remove bookmark", "إزالة الإشارة المرجعية"),
    ("Add bookmark", "إضافة إشارة مرجعية"),
    ("Go to page", "الانتقال إلى الصفحة"),
    ("Previous chapter", "الفصل السابق"),
    ("Next chapter", "الفصل التالي"),
    ("Book map", "خريطة الكتاب"),
    ("Custom hidden flows", "المقاطع المخفية المخصصة"),
    ("Page browser", "متصفح الصفحات"),
    ("Skim", "استعراض"),
    ("Chapter navigation", "التنقل بين الفصول"),
    ("Auto turn", "التقليب التلقائي"),
    ("Hide non-linear fragments", "إخفاء المقاطع غير الخطية"),
    (
        "Default for non-linear fragments",
        "الافتراضي للمقاطع غير الخطية",
    ),
    ("Page numbering", "ترقيم الصفحات"),
    ("Stable page number list", "قائمة أرقام الصفحات الثابتة"),
    ("Stable pages in footer", "الصفحات الثابتة في التذييل"),
    ("Printed pages in footer", "الصفحات المطبوعة في التذييل"),
    ("Stable pages in margin", "الصفحات الثابتة في الهامش"),
    ("Printed pages in margin", "الصفحات المطبوعة في الهامش"),
    ("Links on this page", "الروابط في هذه الصفحة"),
    ("Previous location", "الموضع السابق"),
    ("Next location", "الموضع التالي"),
    ("Location history", "سجل المواضع"),
    ("Footnote previews", "معاينات الحواشي"),
    ("Preview more links", "معاينة المزيد من الروابط"),
    ("Previous saved mark", "العلامة المحفوظة السابقة"),
    ("Next saved mark", "العلامة المحفوظة التالية"),
    ("Previous page bookmark", "الإشارة المرجعية السابقة للصفحة"),
    ("Next page bookmark", "الإشارة المرجعية التالية للصفحة"),
    ("First saved mark", "أول علامة محفوظة"),
    ("Last saved mark", "آخر علامة محفوظة"),
    ("Latest saved mark", "أحدث علامة محفوظة"),
];

const ARABIC_SEARCH_LABELS: &[(&str, &str)] = &[
    ("5,000 limit", "حد 5,000"),
    ("All results", "كل النتائج"),
    ("Cancel search", "إلغاء البحث"),
    ("Chapter results", "نتائج الفصل"),
    ("Close search", "إغلاق البحث"),
    ("Details", "التفاصيل"),
    ("Find all", "البحث عن الكل"),
    (
        "Focus results near current page",
        "الانتقال إلى النتائج القريبة من الصفحة الحالية",
    ),
    ("Ignore accents", "تجاهل التشكيل"),
    ("Incomplete · Details", "غير مكتمل · التفاصيل"),
    ("Memory limit", "حد الذاكرة"),
    ("More may be unsearched", "قد تبقى نتائج لم يتم البحث عنها"),
    ("Regular expression", "تعبير نمطي"),
    ("Results", "النتائج"),
    ("Results in current chapter", "النتائج في الفصل الحالي"),
    ("Return to original page", "العودة إلى الصفحة الأصلية"),
    (
        "Scanned skips (at least)",
        "الصفحات المتخطاة التي جرى فحصها (على الأقل)",
    ),
    ("Search details", "تفاصيل البحث"),
    ("Search failed", "فشل البحث"),
    ("Search incomplete", "البحث غير مكتمل"),
    ("Search incomplete · Details", "البحث غير مكتمل · التفاصيل"),
    ("Search match", "مطابقة البحث"),
    (
        "Search result memory limit reached",
        "تم بلوغ حد ذاكرة نتائج البحث",
    ),
    ("Search result options", "خيارات نتائج البحث"),
    ("Search stopped", "توقف البحث"),
    ("Search text", "نص البحث"),
    ("Searching pages", "جارٍ البحث في الصفحات"),
    ("Showing first 5,000 matches", "عرض أول 5,000 نتيجة"),
    (
        "Showing the first 5,000 matches on this page",
        "عرض أول 5,000 نتيجة في هذه الصفحة",
    ),
    ("Find in document", "البحث في المستند"),
    ("Search settings", "إعدادات البحث"),
    ("Translate page", "ترجمة الصفحة"),
    ("Search results", "نتائج البحث"),
    ("Search history", "سجل البحث"),
    ("Find bookmarks", "البحث في الإشارات المرجعية"),
    ("Find a setting", "البحث عن إعداد"),
    ("Find a document", "العثور على مستند"),
    ("Dictionary lookup", "البحث في القاموس"),
    ("Wikipedia", "ويكيبيديا"),
    ("Wikipedia settings", "إعدادات ويكيبيديا"),
    ("Online history", "سجل البحث عبر الإنترنت"),
    ("Translation settings", "إعدادات الترجمة"),
    ("Dictionary history", "سجل القاموس"),
    ("Vocabulary", "المفردات"),
    ("Dictionaries", "القواميس"),
    ("No matches", "لا توجد نتائج مطابقة"),
    ("No recent searches", "لا توجد عمليات بحث حديثة"),
    ("Searching chapters", "جارٍ البحث في الفصول"),
    (
        "Some pages could not be searched",
        "تعذر البحث في بعض الصفحات",
    ),
    (
        "This document has no embedded text to search",
        "لا يحتوي هذا المستند على نص مضمّن قابل للبحث",
    ),
    (
        "This document has no searchable text layer",
        "لا يحتوي هذا المستند على طبقة نص قابلة للبحث",
    ),
];

// Only fixed top Library actions belong here, never document names or paths.
const LIBRARY_LABELS: &[(&str, &str)] = &[
    ("Browse Documents", "Duyệt tài liệu"),
    ("Recently read", "Đã đọc gần đây"),
    ("Bookmark browser", "Duyệt dấu trang"),
    ("Open previous document", "Mở tài liệu trước"),
    ("Favorites", "Yêu thích"),
    (
        "Collections and reading lists",
        "Bộ sưu tập và danh sách đọc",
    ),
    ("Current book folder", "Thư mục sách hiện tại"),
    ("Previous file in folder", "Tệp trước trong thư mục"),
    ("Next file in folder", "Tệp tiếp trong thư mục"),
    ("Move to archive", "Chuyển vào lưu trữ"),
    ("Book details", "Chi tiết sách"),
];

// Fixed titles from the top Appearance, Settings and Tools groups. Dynamic
// detail strings may contain user-selected fonts or folders and stay untouched.
const TOP_CONTROL_LABELS: &[(&str, &str)] = &[
    ("View settings", "Cài đặt hiển thị"),
    ("Panel zoom options", "Tùy chọn thu phóng khung"),
    ("Recognition language", "Ngôn ngữ nhận dạng"),
    ("Text settings", "Cài đặt văn bản"),
    ("Reading font", "Phông chữ đọc"),
    ("Reading profiles", "Hồ sơ đọc"),
    ("Reading guides", "Đường hướng dẫn đọc"),
    ("Typography rules", "Quy tắc kiểu chữ"),
    ("Switch to pages", "Chuyển sang lật trang"),
    ("Switch to continuous scroll", "Chuyển sang cuộn liên tục"),
    ("Larger text", "Chữ lớn hơn"),
    ("Smaller text", "Chữ nhỏ hơn"),
    ("Set font size", "Đặt cỡ chữ"),
    ("Wider margins", "Lề rộng hơn"),
    ("Narrower margins", "Lề hẹp hơn"),
    ("More line spacing", "Giãn dòng thêm"),
    ("Less line spacing", "Giãn dòng ít hơn"),
    ("Text alignment", "Căn chỉnh văn bản"),
    ("Hyphenation", "Ngắt từ"),
    ("Use regular body text", "Dùng nét chữ thường"),
    ("Use bold body text", "Dùng chữ đậm"),
    ("Use publisher fonts", "Dùng phông của nhà xuất bản"),
    ("Use selected reading font", "Dùng phông chữ đã chọn"),
    ("Reset text settings", "Đặt lại kiểu chữ"),
    ("Zoom to page", "Thu phóng trang"),
    ("Zoom to content", "Thu phóng nội dung"),
    ("Manual zoom", "Thu phóng thủ công"),
    ("Fit full", "Vừa toàn khung"),
    ("Fit page", "Vừa trang"),
    ("Fit width", "Vừa chiều rộng"),
    ("Fit height", "Vừa chiều cao"),
    ("Rotate", "Xoay"),
    ("One page", "Một trang"),
    ("Two pages", "Hai trang"),
    ("Page turns", "Lật trang"),
    ("Scroll", "Cuộn"),
    ("Left to right", "Trái sang phải"),
    ("Right to left", "Phải sang trái"),
    ("Highlight style", "Kiểu tô sáng"),
    ("Quickstart guide", "Hướng dẫn bắt đầu"),
    ("Interface language", "Ngôn ngữ giao diện"),
    ("Bookmarks and notes", "Dấu trang và ghi chú"),
    ("Selection dialog position", "Vị trí hộp chọn"),
    ("Long-press on text", "Nhấn giữ văn bản"),
    ("Document defaults", "Mặc định tài liệu"),
    ("Reading gestures", "Cử chỉ đọc"),
    ("Navigation settings", "Cài đặt điều hướng"),
    ("Back and opening position", "Quay lại và vị trí mở sách"),
    ("Notifications", "Thông báo"),
    ("Links", "Liên kết"),
    ("Invert page-turn buttons", "Đảo nút lật trang"),
    ("At the end of a book", "Khi đọc hết sách"),
    ("Save reading data", "Lưu dữ liệu đọc"),
    ("Book metadata location", "Vị trí siêu dữ liệu sách"),
    ("Book metadata archive", "Kho siêu dữ liệu sách"),
    ("Style tweaks", "Điều chỉnh kiểu"),
    ("Font size rendering", "Cách hiển thị cỡ chữ"),
    ("Interface palette", "Giao diện sáng tối"),
    ("Screen orientation", "Hướng màn hình"),
    ("Refresh screen now", "Làm mới màn hình"),
    ("Reading status bar", "Thanh trạng thái đọc"),
    ("Front light −", "Đèn trước −"),
    ("Front light +", "Đèn trước +"),
    ("Warmth −", "Độ ấm −"),
    ("Warmth +", "Độ ấm +"),
    ("Night pages", "Trang ban đêm"),
    ("Reading toolbar size", "Cỡ thanh công cụ đọc"),
    ("Full screen refresh", "Làm mới toàn màn hình"),
    ("Menu activation", "Mở trình đơn"),
    ("Lock page touch", "Khóa cảm ứng trang"),
    ("Normal contrast", "Tương phản thường"),
    ("Higher contrast", "Tăng tương phản"),
    ("Crop", "Cắt lề"),
    ("Columns", "Cột"),
    ("Semi-auto crop", "Cắt lề bán tự động"),
    ("Recognize text", "Nhận dạng văn bản"),
    ("Read text", "Đọc văn bản"),
    ("Reflow scan", "Sắp xếp lại bản quét"),
    ("Read timer", "Hẹn giờ đọc"),
    ("Reading statistics", "Thống kê đọc"),
    ("Saved marks", "Dấu đã lưu"),
    ("Import KOReader position", "Nhập vị trí KOReader"),
    ("Reading data", "Dữ liệu đọc"),
    ("Book shortcuts", "Lối tắt sách"),
];

// Arabic titles for the fixed top-control group. Keep this catalog separate
// from book, author, and document text; only Reader-owned labels are passed in.
const ARABIC_TOP_CONTROL_LABELS: &[(&str, &str)] = &[
    ("View settings", "إعدادات العرض"),
    ("Panel zoom options", "خيارات تكبير اللوحات"),
    ("Recognition language", "لغة التعرف"),
    ("Text settings", "إعدادات النص"),
    ("Reading font", "خط القراءة"),
    ("Reading profiles", "ملفات أنماط القراءة"),
    ("Reading guides", "أدلة القراءة"),
    ("Typography rules", "قواعد تنسيق النص"),
    ("Switch to pages", "التبديل إلى عرض الصفحات"),
    (
        "Switch to continuous scroll",
        "التبديل إلى التمرير المتواصل",
    ),
    ("Larger text", "تكبير حجم النص"),
    ("Smaller text", "تصغير حجم النص"),
    ("Set font size", "ضبط حجم الخط"),
    ("Wider margins", "توسيع الهوامش"),
    ("Narrower margins", "تضييق الهوامش"),
    ("More line spacing", "زيادة المسافة بين الأسطر"),
    ("Less line spacing", "تقليل المسافة بين الأسطر"),
    ("Text alignment", "محاذاة النص"),
    ("Hyphenation", "تجزئة الكلمات"),
    ("Use regular body text", "استخدام نص عادي للمتن"),
    ("Use bold body text", "استخدام نص عريض للمتن"),
    ("Use publisher fonts", "استخدام خطوط الناشر"),
    ("Use selected reading font", "اعتماد خط القراءة المختار"),
    ("Reset text settings", "إعادة ضبط إعدادات النص"),
    ("Zoom to page", "ملاءمة الصفحة مع الشاشة"),
    ("Zoom to content", "ملاءمة المحتوى مع الشاشة"),
    ("Manual zoom", "ضبط التكبير يدويًا"),
    ("Fit full", "ملاءمة العرض بالكامل"),
    ("Fit page", "احتواء الصفحة"),
    ("Fit width", "احتواء عرض الصفحة"),
    ("Fit height", "احتواء ارتفاع الصفحة"),
    ("Rotate", "تدوير الصفحة"),
    ("One page", "صفحة مفردة"),
    ("Two pages", "صفحتان متجاورتان"),
    ("Page turns", "تقليب الصفحات"),
    ("Scroll", "التمرير المستمر"),
    ("Left to right", "اتجاه من اليسار إلى اليمين"),
    ("Right to left", "اتجاه من اليمين إلى اليسار"),
    ("Highlight style", "نمط التظليل"),
    ("Quickstart guide", "دليل البدء السريع"),
    ("Interface language", "لغة الواجهة"),
    ("Bookmarks and notes", "الإشارات المرجعية والملاحظات"),
    ("Selection dialog position", "موضع نافذة التحديد"),
    ("Long-press on text", "الضغط المطوّل على النص"),
    ("Document defaults", "الإعدادات الافتراضية للمستند"),
    ("Reading gestures", "إيماءات القراءة"),
    ("Navigation settings", "إعدادات التنقل"),
    ("Back and opening position", "الرجوع وموضع الفتح"),
    ("Notifications", "التنبيهات"),
    ("Links", "إعدادات الروابط"),
    ("Invert page-turn buttons", "عكس أزرار تقليب الصفحات"),
    ("At the end of a book", "الإجراء عند نهاية الكتاب"),
    ("Save reading data", "حفظ بيانات القراءة"),
    ("Book metadata location", "موقع بيانات الكتاب الوصفية"),
    ("Book metadata archive", "أرشيف بيانات الكتب الوصفية"),
    ("Style tweaks", "تعديلات تنسيق الكتاب"),
    ("Font size rendering", "طريقة عرض حجم الخط"),
    ("Interface palette", "سمة الواجهة"),
    ("Screen orientation", "اتجاه الشاشة"),
    ("Refresh screen now", "تحديث الشاشة الآن"),
    ("Reading status bar", "شريط حالة القراءة"),
    ("Front light −", "خفض الإضاءة الأمامية"),
    ("Front light +", "رفع الإضاءة الأمامية"),
    ("Warmth −", "خفض دفء الإضاءة"),
    ("Warmth +", "رفع دفء الإضاءة"),
    ("Night pages", "صفحات الوضع الليلي"),
    ("Reading toolbar size", "حجم شريط أدوات القراءة"),
    ("Full screen refresh", "تحديث الشاشة بالكامل"),
    ("Menu activation", "طريقة فتح القائمة"),
    ("Lock page touch", "قفل لمس الصفحة"),
    ("Normal contrast", "تباين عادي"),
    ("Higher contrast", "تباين أعلى"),
    ("Crop", "قص حواف الصفحة"),
    ("Columns", "أعمدة الصفحة"),
    ("Semi-auto crop", "قص شبه تلقائي"),
    ("Recognize text", "التعرّف على النص"),
    ("Read text", "قراءة النص"),
    ("Reflow scan", "إعادة تدفق الصفحة الممسوحة"),
    ("Read timer", "مؤقت القراءة"),
    ("Reading statistics", "إحصاءات القراءة"),
    ("Saved marks", "العلامات المحفوظة"),
    ("Import KOReader position", "استيراد موضع KOReader"),
    ("Reading data", "بيانات القراءة"),
    ("Book shortcuts", "اختصارات الكتاب"),
];

// Text → Style contains fixed labels and numeric settings only, never font names.
const TEXT_STYLE_LABELS: &[(&str, &str)] = &[
    ("Font weight", "Độ đậm chữ"),
    ("Font contrast", "Độ tương phản chữ"),
    ("Alignment", "Căn chỉnh"),
    ("Hyphenation", "Ngắt từ"),
    ("Custom rules", "Quy tắc tùy chỉnh"),
    ("Publisher", "Nhà xuất bản"),
    ("Start", "Đầu dòng"),
    ("Center", "Giữa"),
    ("Justify", "Căn đều"),
    ("Automatic", "Tự động"),
    ("Algorithmic", "Thuật toán"),
    ("Authored", "Theo tác giả"),
    ("Off", "Tắt"),
    ("On", "Bật"),
    ("Use publisher fonts", "Dùng phông của nhà xuất bản"),
    ("Use selected font", "Dùng phông đã chọn"),
    ("Reset text settings", "Đặt lại kiểu chữ"),
];

// Fixed-document View → Layout rows and choices contain no user-supplied labels.
const VIEW_LAYOUT_LABELS: &[(&str, &str)] = &[
    ("Reading mode", "Chế độ đọc"),
    ("Page gap", "Khoảng cách trang"),
    ("Page layout", "Bố cục trang"),
    ("Page overlap", "Phần trang chồng"),
    ("Overlap marker", "Dấu phần chồng"),
    ("Reading direction", "Hướng đọc"),
    ("Reading profiles", "Hồ sơ đọc"),
    ("Page turns", "Lật trang"),
    ("Scroll", "Cuộn"),
    ("One page", "Một trang"),
    ("Two pages", "Hai trang"),
    ("Off", "Tắt"),
    ("On", "Bật"),
    ("No indicator", "Không có dấu"),
    ("Gray out", "Tô xám"),
    ("Arrow", "Mũi tên"),
    ("Solid line", "Đường liền"),
    ("Dashed line", "Đường đứt"),
    ("Left to right", "Trái sang phải"),
    ("Right to left", "Phải sang trái"),
    ("Profiles", "Hồ sơ"),
];

// Reflow Text → Layout controls and choice labels are Reader-owned.
const TEXT_LAYOUT_LABELS: &[(&str, &str)] = &[
    ("Render mode", "Chế độ kết xuất"),
    ("New-book mode", "Chế độ cho sách mới"),
    ("Pages · single view here", "Trang · chỉ một trang ở đây"),
    ("Pages", "Trang"),
    ("One page", "Một trang"),
    ("Two pages", "Hai trang"),
    ("Line spacing", "Giãn dòng"),
    ("Set value", "Đặt giá trị"),
    ("Page overlap", "Phần trang chồng"),
    ("Overlap marker", "Dấu phần chồng"),
    ("On", "Bật"),
    ("Off", "Tắt"),
    ("No indicator", "Không có dấu"),
    ("Gray out", "Tô xám"),
    ("Arrow", "Mũi tên"),
    ("Solid line", "Đường liền"),
    ("Dashed line", "Đường đứt"),
    ("Less", "Ít hơn"),
    ("More", "Nhiều hơn"),
    ("Legacy", "Cũ"),
    ("Flat", "Phẳng"),
    ("Book", "Sách"),
];

// Fixed controls used by Type, Margins, Spacing, Rendering, View and Scan.
// These panels do not place document titles or user-selected font names in rows.
const OTHER_BOTTOM_LABELS: &[(&str, &str)] = &[
    ("Font size", "Cỡ chữ"),
    ("Smaller text", "Chữ nhỏ hơn"),
    ("Larger text", "Chữ lớn hơn"),
    ("More", "Thêm"),
    ("Reading mode", "Chế độ đọc"),
    ("Page turns", "Lật trang"),
    ("Scroll", "Cuộn"),
    ("Reading font", "Phông chữ đọc"),
    ("Text settings", "Cài đặt văn bản"),
    ("Profiles", "Hồ sơ"),
    ("Top and bottom", "Trên và dưới"),
    ("L/R preset", "Mẫu lề trái/phải"),
    ("L/R margins", "Lề trái/phải"),
    ("Top presets", "Mức lề trên"),
    ("Bottom presets", "Mức lề dưới"),
    ("Independent", "Độc lập"),
    ("Linked", "Liên kết"),
    ("Reset margins", "Đặt lại lề"),
    ("Set", "Đặt"),
    ("Word spacing", "Khoảng cách từ"),
    ("Small", "Nhỏ"),
    ("Medium", "Vừa"),
    ("Large", "Lớn"),
    ("Letter spacing", "Khoảng cách chữ"),
    ("Tight", "Hẹp"),
    ("Normal", "Bình thường"),
    ("Wide", "Rộng"),
    ("Wider", "Rộng hơn"),
    ("Word expansion", "Mở rộng khoảng từ"),
    ("None", "Không"),
    ("Some", "Một ít"),
    ("Style tweaks", "Điều chỉnh kiểu"),
    ("Open", "Mở"),
    (
        "Base stylesheet (hold for default)",
        "Kiểu cơ sở (nhấn giữ để mặc định)",
    ),
    ("Auto", "Tự động"),
    ("Traditional", "Truyền thống"),
    ("Publisher CSS", "CSS nhà xuất bản"),
    ("Off", "Tắt"),
    ("On", "Bật"),
    ("Embedded fonts", "Phông chữ nhúng"),
    ("Details", "Chi tiết"),
    ("Zoom (dpi)", "Thu phóng (dpi)"),
    ("Custom zoom", "Thu phóng tùy chỉnh"),
    ("Set value", "Đặt giá trị"),
    ("Font kerning", "Khoảng cách cặp chữ"),
    ("Fast", "Nhanh"),
    ("Good", "Tốt"),
    ("Best", "Tốt nhất"),
    ("Font hinting", "Làm nét chữ"),
    ("Native", "Gốc"),
    ("Image scaling", "Thu phóng hình"),
    ("Night images", "Hình ban đêm"),
    ("Original", "Nguyên bản"),
    ("Inverted", "Đảo màu"),
    ("Fit", "Vừa khung"),
    ("Fit page", "Vừa trang"),
    ("Fit width", "Vừa chiều rộng"),
    ("Fit height", "Vừa chiều cao"),
    ("Zoom factor", "Hệ số thu phóng"),
    ("Fine", "Tinh chỉnh"),
    ("Zoom to", "Thu phóng đến"),
    ("Page", "Trang"),
    ("Content", "Nội dung"),
    ("Manual", "Thủ công"),
    ("Full", "Toàn khung"),
    ("Width", "Chiều rộng"),
    ("Height", "Chiều cao"),
    ("Zoom", "Thu phóng"),
    ("Columns", "Cột"),
    ("Rows", "Hàng"),
    ("Custom", "Tùy chỉnh"),
    ("Rotation", "Xoay"),
    ("Image dithering", "Hòa sắc hình"),
    ("Contrast", "Độ tương phản"),
    ("Fine contrast", "Tinh chỉnh tương phản"),
    ("Adaptive", "Thích ứng"),
    ("Normal contrast", "Tương phản thường"),
    ("Higher contrast", "Tăng tương phản"),
    ("Scan white level", "Mức trắng bản quét"),
    ("Low", "Thấp"),
    ("High", "Cao"),
    ("Auto straighten", "Tự làm thẳng"),
    ("Text selection", "Chọn văn bản"),
    ("Embedded first", "Ưu tiên văn bản nhúng"),
    ("Force OCR", "Luôn dùng OCR"),
    ("Decrease 1°", "Giảm 1°"),
    ("Increase 1°", "Tăng 1°"),
    ("Crop", "Cắt lề"),
    ("Semi-auto crop", "Cắt lề bán tự động"),
    ("Recognize text", "Nhận dạng văn bản"),
    ("Read text", "Đọc văn bản"),
    ("Reflow scan", "Sắp xếp lại bản quét"),
];

const OTHER_BOTTOM_PREFIXES: &[(&str, &str)] = &[
    ("Size · ", "Cỡ · "),
    ("Left · ", "Trái · "),
    ("Right · ", "Phải · "),
    ("Top · ", "Trên · "),
    ("Bottom · ", "Dưới · "),
    ("Legacy: ", "Cũ: "),
    ("Fine tune · ", "Tinh chỉnh · "),
    ("CJK width · ", "Độ rộng CJK · "),
    ("Fine · ", "Điều chỉnh · "),
    ("Limit · ", "Giới hạn · "),
    ("Margin · ", "Lề · "),
];

// Pages grid labels are fixed actions, never document or user content.
const PAGE_ACTION_LABELS: &[(&str, &str)] = &[
    ("First page", "Trang đầu"),
    ("Last page", "Trang cuối"),
    ("Random page", "Trang ngẫu nhiên"),
    ("Thumbnails", "Ảnh thu nhỏ"),
    ("Skim", "Đọc lướt"),
    ("Add bookmark", "Thêm dấu trang"),
    ("Pin current location", "Ghim vị trí hiện tại"),
    ("Replace pinned location", "Thay vị trí đã ghim"),
    ("Go to pinned location", "Đến vị trí đã ghim"),
    ("Remove pinned location", "Bỏ vị trí đã ghim"),
    ("Links", "Liên kết"),
    ("History", "Lịch sử"),
    ("Previous location", "Vị trí trước"),
    ("Matches", "Kết quả tìm kiếm"),
];

const ARABIC_PAGE_ACTION_LABELS: &[(&str, &str)] = &[
    ("First page", "الصفحة الأولى"),
    ("Last page", "الصفحة الأخيرة"),
    ("Random page", "صفحة عشوائية"),
    ("Thumbnails", "صور مصغّرة للصفحات"),
    ("Skim", "استعراض الصفحات"),
    ("Add bookmark", "إضافة إشارة مرجعية"),
    ("Pin current location", "تثبيت الموضع الحالي"),
    ("Replace pinned location", "استبدال الموضع المثبّت"),
    ("Go to pinned location", "الانتقال إلى الموضع المثبّت"),
    ("Remove pinned location", "إزالة الموضع المثبّت"),
    ("Links", "روابط الصفحة"),
    ("History", "سجل المواضع"),
    ("Previous location", "الموضع السابق في الكتاب"),
    ("Matches", "نتائج المطابقة"),
];

// Fixed footer settings titles only; font names, custom text and dynamic details stay untouched.
const FOOTER_SETTINGS_TITLES: &[(&str, &str)] = &[
    ("Wi-Fi status", "Trạng thái Wi-Fi"),
    ("Status bar presets", "Mẫu thanh trạng thái"),
    ("Item font", "Phông chữ của mục"),
    ("Status text", "Văn bản trạng thái"),
    ("Item font size", "Cỡ chữ của mục"),
    ("Container height", "Chiều cao vùng chứa"),
    ("Container bottom margin", "Lề dưới vùng chứa"),
    ("Bold text", "Chữ đậm"),
    ("Progress bar", "Thanh tiến độ"),
    ("Progress bar position", "Vị trí thanh tiến độ"),
    ("Progress bar thickness", "Độ dày thanh tiến độ"),
    (
        "Progress bar minimum width",
        "Độ rộng tối thiểu thanh tiến độ",
    ),
    (
        "Lock progress bar width at minimum",
        "Khóa độ rộng thanh tiến độ ở mức tối thiểu",
    ),
    ("Progress bar margins", "Lề thanh tiến độ"),
    ("Show initial position marker", "Hiện dấu vị trí ban đầu"),
    ("Status item separator", "Dấu phân cách mục trạng thái"),
    ("Show footer separator", "Hiện đường phân cách chân trang"),
    ("Status item symbols", "Ký hiệu mục trạng thái"),
    (
        "Pages left includes current page",
        "Số trang còn lại tính cả trang hiện tại",
    ),
    ("Progress percentage digits", "Số chữ số phần trăm tiến độ"),
    ("Footer alignment", "Căn chỉnh chân trang"),
    ("Top status header", "Thanh trạng thái trên"),
    (
        "About the top status header",
        "Giới thiệu thanh trạng thái trên",
    ),
    ("Refresh header automatically", "Tự làm mới thanh trên"),
    ("Header book title", "Tên sách trên thanh trên"),
    ("Header book author", "Tác giả trên thanh trên"),
    ("Header current time", "Giờ hiện tại trên thanh trên"),
    ("Header current page", "Trang hiện tại trên thanh trên"),
    ("Header total pages", "Tổng số trang trên thanh trên"),
    (
        "Header progress percentage",
        "Phần trăm tiến độ trên thanh trên",
    ),
    ("Header chapter marks", "Dấu chương trên thanh trên"),
    ("Header battery status", "Trạng thái pin trên thanh trên"),
    ("Header font size", "Cỡ chữ thanh trên"),
    ("Cycle custom items", "Lần lượt hiện mục tùy chỉnh"),
    ("Show items together", "Hiện các mục cùng nhau"),
    ("Overlap status bar", "Chồng lên thanh trạng thái"),
    ("Chapter markers", "Dấu chương"),
    ("Chapter marker thickness", "Độ dày dấu chương"),
    (
        "Lock status bar taps",
        "Khóa thao tác chạm thanh trạng thái",
    ),
    (
        "Hold status bar to skim",
        "Nhấn giữ thanh trạng thái để đọc lướt",
    ),
    ("Item maximum width", "Độ rộng tối đa của mục"),
    ("Visible status items", "Các mục trạng thái hiển thị"),
    ("Memory usage", "Mức dùng bộ nhớ"),
    ("Auto refresh items", "Tự làm mới các mục"),
    ("Hide inactive items", "Ẩn mục không hoạt động"),
    ("Hide battery when above", "Ẩn pin khi trên mức"),
    ("Custom text", "Văn bản tùy chỉnh"),
    ("Edit custom text", "Sửa văn bản tùy chỉnh"),
    ("Number of repetitions", "Số lần lặp"),
    ("Custom text tokens", "Ký hiệu văn bản tùy chỉnh"),
    ("Status item order", "Thứ tự mục trạng thái"),
    (
        "Time estimate in combined status",
        "Ước tính thời gian trong trạng thái kết hợp",
    ),
    ("12-hour clock", "Đồng hồ 12 giờ"),
];

// Fixed reading-font chooser/report controls; font filenames and family names stay untouched.
const READING_FONT_LABELS: &[(&str, &str)] = &[
    ("Generate and open font test document", "Tạo và mở tài liệu thử phông chữ"),
    ("Uses reader/data/font-test-sample.html when present", "Dùng reader/data/font-test-sample.html nếu có"),
    ("Device fonts", "Phông chữ thiết bị"),
    ("Add more fonts", "Thêm phông chữ"),
    (
        "Copy fonts to reader/data/fonts or a subfolder",
        "Sao chép phông chữ vào reader/data/fonts hoặc thư mục con",
    ),
    ("Preview unavailable", "Không thể xem trước"),
    ("Selected", "Đã chọn"),
    ("Embedded fonts", "Phông chữ nhúng"),
    (
        "Checking the book’s font families…",
        "Đang kiểm tra các họ phông của sách…",
    ),
    ("Usage in the whole book", "Mức sử dụng trong toàn bộ sách"),
    (
        "Usage checked in the current chapter",
        "Đã kiểm tra sử dụng trong chương hiện tại",
    ),
    (
        "Embedded fonts are off for this layout",
        "Phông chữ nhúng đang tắt cho bố cục này",
    ),
    (
        "No supported bundled fonts found",
        "Không tìm thấy phông đi kèm được hỗ trợ",
    ),
    ("Used", "Được dùng"),
    ("Not used", "Không được dùng"),
    ("Usage unchecked", "Chưa kiểm tra sử dụng"),
    ("Previous", "Trước"),
    ("Next", "Tiếp"),
    ("Done", "Xong"),
    ("Additional fallback fonts", "Phông chữ dự phòng bổ sung"),
    (
        "Adjust fallback font sizes",
        "Điều chỉnh cỡ phông chữ dự phòng",
    ),
    (
        "Check script coverage and glyph shape",
        "Kiểm tra phạm vi chữ viết và hình dạng ký tự",
    ),
    ("Fallback", "Dự phòng"),
    ("Fallback font", "Phông chữ dự phòng"),
    ("Font menu preferences", "Tùy chọn trình đơn phông chữ"),
    ("Font roles", "Vai trò phông chữ"),
    ("Font test", "Kiểm tra phông chữ"),
    (
        "Ignore publisher font names",
        "Bỏ qua tên phông của nhà xuất bản",
    ),
    ("Monospace font scaling", "Tỷ lệ phông chữ đơn cách"),
    ("Off", "Tắt"),
    ("Off · alphabetical", "Tắt · theo thứ tự chữ cái"),
    ("On", "Bật"),
    (
        "On · match lowercase x-height",
        "Bật · khớp chiều cao chữ thường",
    ),
    (
        "On · use generic family choices",
        "Bật · dùng lựa chọn họ phông chung",
    ),
    (
        "Show font names in their own face",
        "Hiện tên phông bằng kiểu chữ tương ứng",
    ),
    ("Sort by recently selected", "Sắp xếp theo lần chọn gần đây"),
    ("this book", "sách này"),
    (
        "Font family font set for this book only.",
        "Đã đặt phông chữ cho họ phông chỉ với sách này.",
    ),
    ("New", "Mới"),
    (
        "Clear recently selected fonts",
        "Xóa danh sách phông chữ đã chọn gần đây",
    ),
    (
        "Recently selected fonts cleared",
        "Đã xóa danh sách phông chữ đã chọn gần đây",
    ),
    (
        "Tap to add or remove. Selected order sets priority.",
        "Chạm để thêm hoặc xóa. Thứ tự chọn xác định mức ưu tiên.",
    ),
    (
        "Tap to choose the next font",
        "Chạm để chọn phông chữ tiếp theo",
    ),
    (
        "Use additional fallback fonts",
        "Dùng thêm phông chữ dự phòng",
    ),
    (
        "Used for characters the book's font lacks",
        "Dùng cho ký tự không có trong phông của sách",
    ),
];

// Fixed footer settings values; user font names, custom text and numeric values stay untouched.
const FOOTER_SETTINGS_STATUSES: &[(&str, &str)] = &[
    ("On", "Bật"),
    ("Off", "Tắt"),
    ("Combined", "Kết hợp"),
    ("Page numbers", "Số trang"),
    ("Book progress", "Tiến độ sách"),
    ("Chapter and page", "Chương và trang"),
    ("Chapter pages left", "Trang còn lại trong chương"),
    ("Chapter time left", "Thời gian còn lại trong chương"),
    ("Book time left", "Thời gian còn lại trong sách"),
    ("Custom items", "Mục tùy chỉnh"),
    ("Minimal", "Tối giản"),
    ("Whole book", "Toàn bộ sách"),
    ("Current chapter", "Chương hiện tại"),
    ("Above status text", "Trên văn bản trạng thái"),
    ("Alongside status text", "Bên cạnh văn bản trạng thái"),
    ("Below status text", "Dưới văn bản trạng thái"),
    ("Thin", "Mỏng"),
    ("Medium", "Vừa"),
    ("Thick", "Dày"),
    ("Left", "Trái"),
    ("Center", "Giữa"),
    ("Right", "Phải"),
    ("Hyphen (-)", "Gạch nối (-)"),
    ("Vertical bar (|)", "Gạch đứng (|)"),
    ("Bullet (•)", "Dấu đầu dòng (•)"),
    ("Dot (·)", "Dấu chấm (·)"),
    ("No separator", "Không có dấu phân cách"),
    ("Icons", "Biểu tượng"),
    ("Letters", "Chữ cái"),
    ("Compact", "Gọn"),
    ("0 decimal places", "0 chữ số thập phân"),
    ("1 decimal place", "1 chữ số thập phân"),
    ("2 decimal places", "2 chữ số thập phân"),
    ("Chapter", "Chương"),
    ("Book", "Sách"),
    (
        "Tap the status bar to show one selected item at a time",
        "Chạm thanh trạng thái để lần lượt hiện từng mục đã chọn",
    ),
    (
        "Book author, book title, and chapter title",
        "Tác giả, tên sách và tên chương",
    ),
    (
        "On · When items share one line with no alongside track",
        "Bật · khi các mục chung một dòng và không có thanh bên cạnh",
    ),
    (
        "Off · Fill the space between arranged items",
        "Tắt · lấp khoảng trống giữa các mục",
    ),
    (
        "Show supported book, page, time and battery values",
        "Hiện giá trị sách, trang, thời gian và pin được hỗ trợ",
    ),
];

// Fixed status-bar controls and token explanations; user names and literal tokens stay untouched.
const STATUS_BAR_SETTINGS_LABELS: &[(&str, &str)] = &[
    ("Save current status bar", "Lưu thanh trạng thái hiện tại"),
    (
        "Save the current layout and progress bar options",
        "Lưu bố cục và tùy chọn thanh tiến độ hiện tại",
    ),
    ("Open preset actions", "Mở tùy chọn mẫu"),
    ("Apply to this Reader", "Áp dụng cho Reader này"),
    (
        "Update from current status bar",
        "Cập nhật từ thanh trạng thái hiện tại",
    ),
    ("Rename", "Đổi tên"),
    ("Delete", "Xóa"),
    ("Saved status bar preset", "Mẫu thanh trạng thái đã lưu"),
    ("Battery icon", "Biểu tượng pin"),
    ("Battery percentage", "Phần trăm pin"),
    ("On", "Bật"),
    ("Off", "Tắt"),
    ("Book title", "Tên sách"),
    ("Author", "Tác giả"),
    ("Series name and position", "Tên và vị trí trong bộ sách"),
    ("Total pages", "Tổng số trang"),
    ("Current page", "Trang hiện tại"),
    (
        "Pages left in the current chapter",
        "Số trang còn lại trong chương hiện tại",
    ),
    (
        "Book progress as a whole percentage",
        "Tiến độ sách theo phần trăm nguyên",
    ),
    (
        "Estimated time left in the book",
        "Thời gian đọc ước tính còn lại trong sách",
    ),
    ("Current chapter title", "Tên chương hiện tại"),
    (
        "Chapter progress as a whole percentage",
        "Tiến độ chương theo phần trăm nguyên",
    ),
    (
        "Estimated time left in the chapter",
        "Thời gian đọc ước tính còn lại trong chương",
    ),
    ("Full file path", "Đường dẫn tệp đầy đủ"),
    ("File name", "Tên tệp"),
    (
        "KOReader battery or charging symbol",
        "Biểu tượng pin hoặc sạc của KOReader",
    ),
    (
        "Selected status-item separator",
        "Dấu phân cách mục trạng thái đã chọn",
    ),
    (
        "Date in year-month-day format",
        "Ngày theo định dạng năm-tháng-ngày",
    ),
    ("Date in month-day format", "Ngày theo định dạng tháng-ngày"),
    (
        "Current time in hour:minute format",
        "Giờ hiện tại theo định dạng giờ:phút",
    ),
    ("Current time with seconds", "Giờ hiện tại có giây"),
    (
        "Two percent signs stay literal",
        "Hai dấu phần trăm được giữ nguyên",
    ),
    (
        "About the top status header",
        "Giới thiệu thanh trạng thái trên",
    ),
    (
        "For reflowable books, the header can appear above the footer in page-turn mode. It hides in continuous scroll.",
        "Với sách có thể dàn trang lại, thanh trên có thể hiện phía trên chân trang khi lật trang. Thanh này ẩn khi cuộn liên tục.",
    ),
    (
        "Swipe up from the bottom and open Screen. Turn on Top status header for this book or set Default for new books. Choose what it shows here.",
        "Vuốt lên từ dưới và mở Màn hình. Bật Thanh trạng thái trên cho sách này hoặc đặt mặc định cho sách mới. Chọn nội dung hiển thị tại đây.",
    ),
    ("Done", "Xong"),
    (
        "Default top status header",
        "Thanh trạng thái trên mặc định",
    ),
    (
        "Show the top status header when you open a new book in page-turn mode?",
        "Hiện thanh trạng thái trên khi mở sách mới ở chế độ lật trang?",
    ),
    (
        "Hide the top status header when you open a new book?",
        "Ẩn thanh trạng thái trên khi mở sách mới?",
    ),
    ("Set as default", "Đặt làm mặc định"),
    ("Cancel", "Hủy"),
];

// Fixed automatic page-turn settings; numeric values and reading behavior stay untouched.
const AUTO_TURN_LABELS: &[(&str, &str)] = &[
    ("Off", "Tắt"),
    ("Selected", "Đã chọn"),
    ("Custom interval", "Khoảng thời gian tùy chỉnh"),
    ("Enter 1 to 86,400 seconds", "Nhập từ 1 đến 86.400 giây"),
    ("Scroll distance", "Khoảng cách cuộn"),
    ("Fixed-page pan", "Dịch trang cố định"),
    ("Decrease by 50%", "Giảm 50%"),
    ("Decrease by 10%", "Giảm 10%"),
    ("Reset to 100%", "Đặt lại 100%"),
    ("Increase by 10%", "Tăng 10%"),
    ("Increase by 50%", "Tăng 50%"),
    ("Move 50 percentage points back", "Lùi 50 điểm phần trăm"),
    ("Move 10 percentage points back", "Lùi 10 điểm phần trăm"),
    ("One visible page at a time", "Mỗi lần một trang hiển thị"),
    (
        "Move 10 percentage points forward",
        "Tiến 10 điểm phần trăm",
    ),
    (
        "Move 50 percentage points forward",
        "Tiến 50 điểm phần trăm",
    ),
    ("Current distance", "Khoảng cách hiện tại"),
    (
        "Open a fixed-page document to change pan behavior",
        "Mở tài liệu trang cố định để đổi cách dịch trang",
    ),
    ("Horizontal overlap", "Chồng lấn ngang"),
    ("Vertical overlap", "Chồng lấn dọc"),
    ("Pan order", "Thứ tự dịch trang"),
    (
        "Vertical first · horizontal at the edge · tap to change",
        "Dọc trước · ngang ở mép · chạm để đổi",
    ),
    (
        "Horizontal first · vertical at the edge · tap to change",
        "Ngang trước · dọc ở mép · chạm để đổi",
    ),
    ("Vertical direction", "Hướng dọc"),
    (
        "Bottom to top · tap to reverse",
        "Dưới lên trên · chạm để đảo",
    ),
    (
        "Top to bottom · tap to reverse",
        "Trên xuống dưới · chạm để đảo",
    ),
    ("Horizontal reading direction", "Hướng đọc ngang"),
    (
        "Right to left · change in View settings",
        "Phải sang trái · đổi trong cài đặt Xem",
    ),
    (
        "Left to right · change in View settings",
        "Trái sang phải · đổi trong cài đặt Xem",
    ),
    ("Use document defaults", "Dùng mặc định của tài liệu"),
];

// Fixed selection settings labels; selected text and settings values stay untouched.
const SELECTION_SETTINGS_LABELS: &[(&str, &str)] = &[
    ("Top", "Trên"),
    ("Center", "Giữa"),
    ("Bottom", "Dưới"),
    ("By selected text", "Cạnh văn bản đã chọn"),
    ("Selected", "Đã chọn"),
    ("Dictionary on a single word", "Từ điển khi chọn một từ"),
    (
        "On · opens the local dictionary",
        "Bật · mở từ điển trên máy",
    ),
    (
        "Off · uses the default action",
        "Tắt · dùng thao tác mặc định",
    ),
    (
        "Auto-scroll when selection reaches a corner",
        "Tự cuộn khi vùng chọn đến góc",
    ),
    ("On", "Bật"),
    ("Off", "Tắt"),
    (
        "Highlight style and color prompt",
        "Hỏi kiểu và màu tô sáng",
    ),
    ("Very long press interval", "Thời gian nhấn rất lâu"),
    ("Ask with popup dialog", "Hỏi bằng cửa sổ nổi"),
    ("Do nothing", "Không làm gì"),
    ("Highlight", "Tô sáng"),
    ("Select and highlight", "Chọn và tô sáng"),
    ("Add note", "Thêm ghi chú"),
    ("Translate", "Dịch"),
    ("Wikipedia", "Wikipedia"),
    ("Dictionary", "Từ điển"),
    ("Full-text search", "Tìm toàn văn"),
    ("Reset to default", "Đặt lại mặc định"),
    ("Style", "Kiểu"),
    ("Color", "Màu"),
    ("Style and color", "Kiểu và màu"),
];

const ARABIC_SELECTION_SETTINGS_LABELS: &[(&str, &str)] = &[
    ("Top", "أعلى"),
    ("Center", "الوسط"),
    ("Bottom", "أسفل"),
    ("By selected text", "بجوار النص المحدد"),
    ("Selected", "محدد"),
    (
        "Dictionary on a single word",
        "القاموس عند تحديد كلمة واحدة",
    ),
    (
        "On · opens the local dictionary",
        "مفعّل · يفتح القاموس المحلي",
    ),
    (
        "Off · uses the default action",
        "متوقف · يستخدم الإجراء الافتراضي",
    ),
    (
        "Auto-scroll when selection reaches a corner",
        "التمرير التلقائي عند وصول التحديد إلى زاوية",
    ),
    ("On", "مفعّل"),
    ("Off", "متوقف"),
    (
        "Highlight style and color prompt",
        "اختيار نمط التمييز ولونه",
    ),
    ("Very long press interval", "مدة الضغط المطوّل جدًا"),
    ("Ask with popup dialog", "السؤال في نافذة منبثقة"),
    ("Do nothing", "لا شيء"),
    ("Highlight", "تمييز"),
    ("Select and highlight", "تحديد وتمييز"),
    ("Add note", "إضافة ملاحظة"),
    ("Translate", "ترجمة"),
    ("Wikipedia", "ويكيبيديا"),
    ("Dictionary", "القاموس"),
    ("Full-text search", "بحث في النص الكامل"),
    ("Reset to default", "استعادة الإعداد الافتراضي"),
    ("Style", "النمط"),
    ("Color", "اللون"),
    ("Style and color", "النمط واللون"),
];

// Fixed Page Browser action labels; page and publisher content stay untouched.
const OVERVIEW_PAGE_ACTION_LABELS: &[(&str, &str)] = &[
    ("Remove page bookmark", "Xóa dấu trang này"),
    ("Bookmark page", "Đánh dấu trang"),
    ("Edit chapter", "Sửa chương"),
    ("Start chapter here", "Bắt đầu chương tại đây"),
    ("Mark flow boundary", "Đánh dấu ranh giới luồng"),
    ("Cancel", "Hủy"),
];

// Fixed saved-mark list settings and paging controls; mark text stays untouched.
const BOOKMARK_LIST_SETTINGS_LABELS: &[(&str, &str)] = &[
    ("Sort by page", "Sắp xếp theo trang"),
    ("Sort by date", "Sắp xếp theo ngày"),
    ("Document reading order", "Thứ tự đọc tài liệu"),
    (
        "Newest and oldest by saved time",
        "Mới nhất và cũ nhất theo thời điểm lưu",
    ),
    ("Selected", "Đã chọn"),
    ("Reverse sorting", "Đảo thứ tự sắp xếp"),
    ("On", "Bật"),
    ("Off", "Tắt"),
    ("Show in highlight rows", "Hiện trong hàng tô sáng"),
    ("Highlighted text", "Văn bản tô sáng"),
    ("Highlighted text and note", "Văn bản tô sáng và ghi chú"),
    (
        "Note if set, otherwise highlighted text",
        "Ghi chú nếu có, nếu không thì hiện văn bản tô sáng",
    ),
    ("Rows per page", "Số hàng mỗi trang"),
    ("Bookmark font size", "Cỡ chữ dấu trang"),
    ("Max lines per bookmark", "Số dòng tối đa mỗi dấu trang"),
    ("Disabled", "Đã tắt"),
    ("Flexible", "Linh hoạt"),
    (
        "Shrink bookmark font size to fit more text",
        "Thu nhỏ chữ dấu trang để hiện thêm văn bản",
    ),
    (
        "Unavailable with flexible rows",
        "Không khả dụng với hàng linh hoạt",
    ),
    (
        "Show separator between items",
        "Hiện đường phân cách giữa các mục",
    ),
    ("Show highlight colors", "Hiện màu tô sáng"),
    (
        "Also show default highlight color",
        "Cũng hiện màu tô sáng mặc định",
    ),
    (
        "Show highlight colors first",
        "Trước tiên hãy bật hiện màu tô sáng",
    ),
    ("Annotation exchange", "Trao đổi chú thích"),
    (
        "No saved marks in this book",
        "Không có dấu đã lưu trong sách này",
    ),
    ("Previous", "Trước"),
    ("Next", "Tiếp"),
    (
        "No matching bookmarks, highlights, or notes",
        "Không có dấu trang, đoạn tô sáng hoặc ghi chú phù hợp",
    ),
    ("No matching saved marks", "Không có dấu đã lưu phù hợp"),
];

// Fixed end-of-document action and preference labels only. The destructive
// confirmation uses its separate shared Sheet and is not localized here.
const END_DOCUMENT_LABELS: &[(&str, &str)] = &[
    ("End of document", "Hết tài liệu"),
    ("Mark as reading", "Đánh dấu đang đọc"),
    ("Mark as finished", "Đánh dấu đã đọc"),
    ("Book status", "Trạng thái sách"),
    ("Go to beginning", "Về đầu sách"),
    ("Open next file", "Mở tệp tiếp"),
    ("Delete file", "Xóa tệp"),
    ("Library", "Thư viện"),
    ("Close", "Đóng"),
    ("Always mark as finished", "Luôn đánh dấu đã đọc"),
    ("Show actions", "Hiện tùy chọn"),
    ("Stay on the last page", "Ở lại trang cuối"),
    ("Show book status", "Hiện trạng thái sách"),
    ("Return to Library", "Về thư viện"),
    (
        "Show book status, then Library",
        "Hiện trạng thái, rồi về thư viện",
    ),
    ("Ask to delete the file", "Hỏi trước khi xóa tệp"),
    ("On", "Bật"),
    ("Off", "Tắt"),
    ("Selected", "Đã chọn"),
    (
        "Selected · Prompts with this folder order",
        "Đã chọn · Sẽ hỏi với cách sắp xếp này",
    ),
];

// Search settings rows are Reader-owned text; numeric values stay verbatim.
const SEARCH_SETTINGS_LABELS: &[(&str, &str)] = &[
    ("Search settings", "Cài đặt tìm kiếm"),
    (
        "Show all results on text selection",
        "Hiện mọi kết quả khi chọn văn bản",
    ),
    ("Fit fixed pages during search", "Vừa trang cố định khi tìm"),
    ("Words in context", "Số từ ngữ cảnh"),
    ("Results per page", "Kết quả mỗi trang"),
    ("Max lines per result", "Số dòng tối đa mỗi kết quả"),
    (
        "Open the results list when you tap Find on selected text",
        "Mở danh sách kết quả khi tìm văn bản đã chọn",
    ),
    (
        "Temporarily show the whole page when finding the next or previous match",
        "Tạm hiện cả trang khi tìm kết quả tiếp hoặc trước",
    ),
    ("Flexible", "Linh hoạt"),
    ("Disabled", "Đã tắt"),
];

// Built-in chapter navigation settings; never chapter titles or user text.
const CHAPTER_NAVIGATION_LABELS: &[(&str, &str)] = &[
    ("Chapter navigation", "Điều hướng chương"),
    ("Back", "Quay lại"),
    ("No previous chapter", "Không có chương trước"),
    ("No next chapter", "Không có chương tiếp"),
    ("No chapter levels", "Không có cấp chương"),
    (
        "The active Contents has no chapter destinations",
        "Mục lục hiện tại không có đích chương",
    ),
    (
        "Use levels for chapter jumps",
        "Dùng cấp mục lục để chuyển chương",
    ),
    (
        "Turn off a level to enable this option",
        "Tắt một cấp để bật tùy chọn này",
    ),
    (
        "Chapter jumps and indexed chapter progress use the included levels",
        "Chuyển chương và tiến độ theo mục lục dùng các cấp đã chọn",
    ),
    (
        "Chapter jumps and reading time use the included levels",
        "Chuyển chương và thời gian đọc dùng các cấp đã chọn",
    ),
    (
        "Chapter jumps, pages left, and reading time use the included levels",
        "Chuyển chương, số trang còn lại và thời gian đọc dùng các cấp đã chọn",
    ),
    (
        "Previous and next chapter use the included levels",
        "Chương trước và tiếp theo dùng các cấp đã chọn",
    ),
    ("Progress markers", "Dấu tiến độ"),
    (
        "The reading header, footer and Skim use the included levels",
        "Thanh trên, thanh dưới và Đọc lướt dùng các cấp đã chọn",
    ),
    (
        "The footer and Skim use the included levels",
        "Thanh dưới và Đọc lướt dùng các cấp đã chọn",
    ),
    (
        "The footer and Skim use included levels when ready",
        "Thanh dưới và Đọc lướt dùng các cấp đã chọn khi sẵn sàng",
    ),
    (
        "The reading header uses the included levels for this book",
        "Thanh trên dùng các cấp đã chọn cho sách này",
    ),
    (
        "Chapter titles from ticks only",
        "Tên chương chỉ từ dấu cấp đã chọn",
    ),
    (
        "Use included levels for the footer and new saved marks",
        "Dùng các cấp đã chọn cho thanh dưới và dấu lưu mới",
    ),
];

const ARABIC_CHAPTER_NAVIGATION_LABELS: &[(&str, &str)] = &[
    ("Chapter navigation", "التنقل بين الفصول"),
    ("Back", "رجوع"),
    ("No previous chapter", "لا يوجد فصل سابق"),
    ("No next chapter", "لا يوجد فصل تالٍ"),
    ("No chapter levels", "لا توجد مستويات للفصول"),
    (
        "The active Contents has no chapter destinations",
        "لا تحتوي المحتويات النشطة على وجهات للفصول",
    ),
    (
        "Use levels for chapter jumps",
        "استخدم المستويات للتنقل بين الفصول",
    ),
    (
        "Turn off a level to enable this option",
        "أوقف مستوى لتمكين هذا الخيار",
    ),
    (
        "Chapter jumps and indexed chapter progress use the included levels",
        "تستخدم قفزات الفصول وتقدم الفهرس المستويات المحددة",
    ),
    (
        "Chapter jumps and reading time use the included levels",
        "تستخدم قفزات الفصول ووقت القراءة المستويات المحددة",
    ),
    (
        "Chapter jumps, pages left, and reading time use the included levels",
        "تستخدم قفزات الفصول والصفحات المتبقية ووقت القراءة المستويات المحددة",
    ),
    (
        "Previous and next chapter use the included levels",
        "يستخدم الفصلان السابق والتالي المستويات المحددة",
    ),
    ("Progress markers", "علامات التقدم"),
    (
        "The reading header, footer and Skim use the included levels",
        "يستخدم رأس القراءة وتذييلها والاستعراض المستويات المحددة",
    ),
    (
        "The footer and Skim use the included levels",
        "يستخدم التذييل والاستعراض المستويات المحددة",
    ),
    (
        "The footer and Skim use included levels when ready",
        "يستخدم التذييل والاستعراض المستويات المحددة عند جاهزيتها",
    ),
    (
        "The reading header uses the included levels for this book",
        "يستخدم رأس القراءة المستويات المحددة لهذا الكتاب",
    ),
    (
        "Chapter titles from ticks only",
        "عناوين الفصول من العلامات فقط",
    ),
    (
        "Use included levels for the footer and new saved marks",
        "استخدم المستويات المحددة للتذييل والعلامات المحفوظة الجديدة",
    ),
];

// Reader-owned Contents settings labels and statuses only.
const CONTENTS_SETTINGS_LABELS: &[(&str, &str)] = &[
    ("Rows per page", "Số hàng mỗi trang"),
    ("Entry font size", "Cỡ chữ mục"),
    ("Show chapter length", "Hiện độ dài chương"),
    ("Dot leaders", "Đường chấm dẫn"),
    ("Alternative table of contents", "Mục lục thay thế"),
    ("On", "Bật"),
    ("Off", "Tắt"),
    (
        "Disable custom contents to switch",
        "Tắt mục lục tùy chỉnh để chuyển",
    ),
    ("Document headings · On", "Tiêu đề tài liệu · Bật"),
    ("Publisher contents · Off", "Mục lục nhà xuất bản · Tắt"),
];

const ARABIC_CONTENTS_SETTINGS_LABELS: &[(&str, &str)] = &[
    ("Rows per page", "الصفوف في الصفحة"),
    ("Entry font size", "حجم خط المدخل"),
    ("Show chapter length", "إظهار طول الفصل"),
    ("Dot leaders", "قادة منقطة"),
    ("Alternative table of contents", "جدول محتويات بديل"),
    ("On", "تشغيل"),
    ("Off", "إيقاف"),
    (
        "Disable custom contents to switch",
        "عطّل المحتويات المخصصة للتبديل",
    ),
    ("Document headings · On", "عناوين المستند · تشغيل"),
    ("Publisher contents · Off", "محتويات الناشر · إيقاف"),
];

// Fixed page-numbering controls; publisher-provided labels are not passed here.
const NUMBERING_LABELS: &[(&str, &str)] = &[
    ("Page numbering", "Đánh số trang"),
    ("Page numbering defaults", "Mặc định đánh số trang"),
    ("Back", "Quay lại"),
    ("Numbering chapters", "Đang đánh số chương"),
    ("Publisher page numbers", "Số trang nhà xuất bản"),
    ("Screen page numbers", "Số trang màn hình"),
    (
        "Follow the current text layout",
        "Theo bố cục văn bản hiện tại",
    ),
    ("Character-count pages", "Trang theo số ký tự"),
    ("Characters per page", "Số ký tự mỗi trang"),
    (
        "Choose a value from 500 to 3,000",
        "Chọn giá trị từ 500 đến 3.000",
    ),
    ("Defaults for new books", "Mặc định cho sách mới"),
    ("Disable default character count", "Tắt số ký tự mặc định"),
    (
        "Override publisher page numbers",
        "Ghi đè số trang nhà xuất bản",
    ),
    (
        "Ask about publisher numbers",
        "Hỏi về số trang nhà xuất bản",
    ),
    ("Stable pages in footer", "Trang cố định ở chân trang"),
    ("Stable pages in margin", "Trang cố định ở lề"),
    ("Margin label size", "Cỡ nhãn ở lề"),
    ("On", "Bật"),
    ("Off", "Tắt"),
];

// Fixed reading-guide UI only; never pass book text or chapter names.
const READING_GUIDE_LABELS: &[(&str, &str)] = &[
    ("Reading guides", "Đường hướng dẫn đọc"),
    ("About reading guides", "Giới thiệu đường hướng dẫn đọc"),
    ("Back", "Quay lại"),
    ("Show reading guides", "Hiện đường hướng dẫn đọc"),
    ("Line thickness", "Độ dày đường"),
    ("Margin from the edges", "Khoảng cách từ mép"),
    ("Line intensity", "Độ đậm đường"),
    ("Move guides inward", "Di chuyển đường vào trong"),
    ("On", "Bật"),
    ("Off", "Tắt"),
    ("Two vertical lines", "Hai đường dọc"),
    (
        "Use them to mark the area to focus on while reading.",
        "Dùng chúng để đánh dấu vùng cần tập trung khi đọc.",
    ),
    ("Moving guides", "Di chuyển đường hướng dẫn"),
    (
        "The lines can move inward as you turn pages. Set the interval to 0 to keep them still.",
        "Các đường có thể dịch vào trong khi lật trang. Đặt khoảng cách lật trang là 0 để giữ nguyên.",
    ),
    ("Enter 1 to 20 pixels", "Nhập từ 1 đến 20 pixel"),
    (
        "Enter 1.0 to 45.0 percent",
        "Nhập từ 1.0 đến 45.0 phần trăm",
    ),
    (
        "Enter 1 to 10, from light to dark",
        "Nhập từ 1 đến 10, từ nhạt đến đậm",
    ),
    (
        "Enter 1 to 9,999 pages, or 0 to keep the guides still",
        "Nhập từ 1 đến 9.999 trang, hoặc 0 để giữ đường cố định",
    ),
    ("Set", "Đặt"),
];

// Fixed bottom typography availability and Style tweaks controls; CSS and user data stay untouched.
const BOTTOM_TYPOGRAPHY_LABELS: &[(&str, &str)] = &[
    ("Copy CSS", "Sao chép CSS"),
    ("CSS", "CSS"),
    (
        "Applied by Reader's layout rather than CSS",
        "Do bố cục của Reader áp dụng, không qua CSS",
    ),
    ("CSS copied", "Đã sao chép CSS"),
    ("Open a reflowable EPUB", "Mở EPUB có thể dàn trang lại"),
    (
        "Requires a horizontal left-to-right EPUB",
        "Cần EPUB ngang từ trái sang phải",
    ),
    ("Requires one-page reading", "Cần chế độ đọc một trang"),
    ("Turn on Publisher CSS", "Bật CSS của nhà xuất bản"),
    ("No embedded fonts found", "Không tìm thấy phông chữ nhúng"),
    (
        "Open a reflowable book first",
        "Trước tiên hãy mở sách có thể dàn trang lại",
    ),
    ("Enable style tweaks", "Bật điều chỉnh kiểu"),
    ("On for this book", "Bật cho sách này"),
    (
        "Off; choices and CSS retained",
        "Tắt; giữ các lựa chọn và CSS",
    ),
    ("Edit book CSS", "Sửa CSS của sách"),
    (
        "Supported CSS only; review before applying",
        "Chỉ hỗ trợ CSS được cho phép; xem lại trước khi áp dụng",
    ),
    ("Import book CSS", "Nhập CSS cho sách"),
    (
        "Copy a .css file to reader/data/style-tweaks",
        "Sao chép tệp .css vào reader/data/style-tweaks",
    ),
    ("Book CSS", "CSS của sách"),
    ("On", "Bật"),
    ("Off; text retained", "Tắt; giữ văn bản"),
    ("Clear book CSS", "Xóa CSS của sách"),
    ("Saved settings preserved", "Đã giữ cài đặt đã lưu"),
    (
        "Unavailable tweaks retained",
        "Đã giữ các điều chỉnh không khả dụng",
    ),
    ("Links", "Liên kết"),
    ("Spacing between paragraphs", "Khoảng cách giữa các đoạn"),
    ("Use book spacing", "Dùng khoảng cách của sách"),
    ("Full", "Đầy đủ"),
    ("Half", "Một nửa"),
    ("None", "Không"),
    ("Images", "Hình ảnh"),
    ("Tables", "Bảng"),
    ("Pseudo-elements", "Phần tử giả"),
    ("List items", "Mục danh sách"),
    ("Normal line height", "Chiều cao dòng thông thường"),
    ("In-page footnote size", "Cỡ chú thích trong trang"),
    ("More footnote options", "Tùy chọn chú thích khác"),
    ("Supported reflow styles", "Kiểu dàn trang được hỗ trợ"),
    (
        "Margins, hiding, floats, arbitrary selectors and vendor hints are not supported.",
        "Không hỗ trợ lề, ẩn nội dung, phần tử nổi, bộ chọn tùy ý và gợi ý của nhà cung cấp.",
    ),
    (
        "When notes appear in the page",
        "Khi chú thích xuất hiện trên trang",
    ),
    (
        "Horizontal reading with marked notes in the same chapter",
        "Đọc ngang với chú thích được đánh dấu trong cùng chương",
    ),
    ("Reader settings still apply", "Cài đặt Reader vẫn áp dụng"),
    (
        "Explicit alignment, font override and line spacing remain independent controls.",
        "Căn lề được chỉ định, ghi đè phông và giãn dòng vẫn là các điều khiển độc lập.",
    ),
    ("Use default", "Dùng mặc định"),
    ("Selected", "Đã chọn"),
    (
        "Inherit future all-books changes",
        "Kế thừa các thay đổi sau này cho mọi sách",
    ),
    ("Override the default", "Ghi đè mặc định"),
    ("Off for this book", "Tắt cho sách này"),
    ("Stop using on all books", "Ngừng dùng cho mọi sách"),
    ("Use on all books", "Dùng cho mọi sách"),
    (
        "Apply to eligible books that use the default",
        "Áp dụng cho sách đủ điều kiện đang dùng mặc định",
    ),
    (
        "Existing books inherit unless they override it",
        "Sách hiện có kế thừa trừ khi ghi đè",
    ),
    (
        "Review a book-specific copy; original file stays unchanged",
        "Xem lại bản sao riêng cho sách; tệp gốc giữ nguyên",
    ),
    ("No CSS files found", "Không tìm thấy tệp CSS"),
    (
        "Copy UTF-8 CSS files to reader/data/style-tweaks",
        "Sao chép tệp CSS UTF-8 vào reader/data/style-tweaks",
    ),
    (
        "Add a named tweak with all-books defaults and per-book overrides",
        "Thêm điều chỉnh có tên với mặc định cho mọi sách và ghi đè theo từng sách",
    ),
    (
        "Adds a reusable entry with all-books and per-book controls",
        "Thêm mục có thể dùng lại với điều khiển cho mọi sách và từng sách",
    ),
    ("Base sheet", "Bảng kiểu cơ sở"),
    (
        "Clears this book's own base stylesheet",
        "Xóa bảng kiểu cơ sở riêng của sách này",
    ),
    ("Import reusable CSS tweak", "Nhập điều chỉnh CSS dùng lại"),
    ("Reusable CSS tweak", "Điều chỉnh CSS dùng lại"),
    ("Reusable CSS tweaks", "Các điều chỉnh CSS dùng lại"),
    (
        "Tap a tweak to set its all-books default or this book's override",
        "Chạm vào điều chỉnh để đặt mặc định cho mọi sách hoặc ghi đè cho sách này",
    ),
    (
        "Use built-in base stylesheet",
        "Dùng bảng kiểu cơ sở tích hợp",
    ),
    (
        "Replaces the built-in base stylesheet for this book",
        "Thay thế bảng kiểu cơ sở tích hợp cho sách này",
    ),
];

// Fixed top Settings descriptions only; user fonts, paths and dynamic notices stay untouched.
const TOP_SETTINGS_DETAIL_LABELS: &[(&str, &str)] = &[
    ("By date", "Theo ngày"),
    ("By page in reading order", "Theo trang trong thứ tự đọc"),
    (
        "Settings for new books; existing books stay unchanged",
        "Cài đặt cho sách mới; sách hiện có giữ nguyên",
    ),
    (
        "Assign taps, holds and swipes",
        "Gán thao tác chạm, nhấn giữ và vuốt",
    ),
    (
        "Touch controls, tap zones and reading direction",
        "Điều khiển cảm ứng, vùng chạm và hướng đọc",
    ),
    (
        "Back action, opening location and Skim position",
        "Thao tác quay lại, vị trí mở và vị trí đọc lướt",
    ),
    (
        "Link taps and return gesture",
        "Chạm liên kết và cử chỉ quay lại",
    ),
    (
        "Previous and next buttons are swapped",
        "Đã đổi chức năng nút trước và tiếp",
    ),
    (
        "Standard physical button directions",
        "Hướng nút vật lý tiêu chuẩn",
    ),
    (
        "Supported user CSS and live defaults",
        "CSS người dùng được hỗ trợ và mặc định hiện hành",
    ),
    ("Light text on dark pages", "Chữ sáng trên trang tối"),
    ("Dark text on light pages", "Chữ tối trên trang sáng"),
    ("Large labels and controls", "Nhãn và điều khiển lớn"),
    ("Compact labels and controls", "Nhãn và điều khiển gọn"),
    (
        "Physical page buttons, Unlock touch and Exit stay available",
        "Nút lật trang vật lý, Mở khóa cảm ứng và Thoát vẫn khả dụng",
    ),
];

// Fixed reading-profile controls; profile names and saved rules stay untouched.
const READING_PROFILE_LABELS: &[(&str, &str)] = &[
    ("Show notification on executing", "Hiện thông báo khi chạy"),
    ("Save current settings", "Lưu cài đặt hiện tại"),
    ("Reflowable books", "Sách có thể dàn trang lại"),
    ("Apply to this book", "Áp dụng cho sách này"),
    ("Show as QuickMenu", "Hiện dưới dạng QuickMenu"),
    ("Book shortcuts", "Lối tắt sách"),
    ("Installed fonts", "Phông chữ đã cài đặt"),
    ("Typography languages", "Ngôn ngữ kiểu chữ"),
    ("Style tweak presets", "Thiết lập điều chỉnh kiểu"),
    ("Highlight outcomes", "Kết quả tô sáng"),
    ("Status bar presets", "Thiết lập thanh trạng thái"),
    (
        "Apply saved settings or choose an action",
        "Áp dụng cài đặt đã lưu hoặc chọn thao tác",
    ),
    ("available actions", "thao tác khả dụng"),
    ("Apply profile", "Áp dụng hồ sơ"),
    (
        "Replace with current settings",
        "Thay bằng cài đặt hiện tại",
    ),
    (
        "Open a reflowable book to use this profile",
        "Mở sách có thể dàn trang lại để dùng hồ sơ này",
    ),
    (
        "Open a matching document to use this profile",
        "Mở tài liệu phù hợp để dùng hồ sơ này",
    ),
    ("Included settings", "Cài đặt được bao gồm"),
    ("Edit actions", "Chỉnh sửa thao tác"),
    ("Selected actions", "Thao tác đã chọn"),
    ("Actions run in this order", "Thao tác chạy theo thứ tự này"),
    ("Tap to remove", "Chạm để xóa"),
    ("Available actions", "Thao tác khả dụng"),
    ("Tap to add", "Chạm để thêm"),
    ("Apply on Reader start", "Áp dụng khi Reader khởi động"),
    ("Apply on book opening", "Áp dụng khi mở sách"),
    ("Apply on book closing", "Áp dụng khi đóng sách"),
    ("Apply on wake", "Áp dụng khi đánh thức"),
    ("Apply on rotation", "Áp dụng khi xoay màn hình"),
    ("Profile rotation modes", "Chế độ xoay hồ sơ"),
    ("Counterclockwise · 90°", "Ngược chiều kim đồng hồ · 90°"),
    ("Upright · 0°", "Thẳng đứng · 0°"),
    ("Clockwise · 90°", "Theo chiều kim đồng hồ · 90°"),
    ("Upside down · 180°", "Lật ngược · 180°"),
    ("selected", "đã chọn"),
    ("Rename", "Đổi tên"),
    ("Duplicate", "Nhân bản"),
    ("Delete", "Xóa"),
    ("Select all", "Chọn tất cả"),
    ("Clear all", "Bỏ chọn tất cả"),
    ("Reading font", "Phông chữ đọc"),
    ("Font size", "Cỡ chữ"),
    ("Content zoom", "Độ phóng nội dung"),
    ("Margins", "Lề"),
    ("Line spacing", "Giãn dòng"),
    ("Word spacing", "Khoảng cách từ"),
    ("Word expansion", "Giãn từ"),
    ("Letter spacing", "Khoảng cách chữ"),
    ("CJK character width", "Chiều rộng ký tự CJK"),
    ("Page turns or scrolling", "Lật trang hoặc cuộn"),
    ("Facing pages", "Trang đối diện"),
    ("Alignment", "Căn lề"),
    ("Font weight", "Độ đậm chữ"),
    ("Font contrast", "Tương phản chữ"),
    ("Publisher styles", "Kiểu của nhà xuất bản"),
    ("Render mode", "Chế độ kết xuất"),
    ("Base stylesheet", "Bảng kiểu cơ sở"),
    ("Kerning", "Chỉnh khoảng cách cặp chữ"),
    ("Font hinting", "Hinting phông chữ"),
    ("Image scaling", "Thay đổi cỡ ảnh"),
    ("Night images", "Ảnh trong chế độ đêm"),
    ("Publisher fonts", "Phông của nhà xuất bản"),
    ("Hyphenation", "Ngắt từ"),
    ("Page overlap", "Chồng lấn trang"),
    (
        "Fit, zoom and reading mode",
        "Vừa trang, phóng và chế độ đọc",
    ),
    ("Page rotation", "Xoay trang"),
    ("Scan contrast", "Tương phản bản quét"),
    ("Scan white level", "Mức trắng bản quét"),
    ("Crop margin", "Lề cắt"),
    ("Auto straighten", "Tự căn thẳng"),
    ("Image dithering", "Hòa sắc ảnh"),
    ("Page gap", "Khoảng cách trang"),
    ("Reflow line spacing", "Giãn dòng khi dàn lại"),
    ("Zoom pan overlap", "Chồng lấn khi dịch lúc phóng"),
    ("Zoom pan direction", "Hướng dịch lúc phóng"),
    ("Reading direction", "Hướng đọc"),
    ("Cancel", "Hủy"),
    ("Replace this profile?", "Thay hồ sơ này?"),
    ("Replace", "Thay thế"),
    ("Delete this profile?", "Xóa hồ sơ này?"),
    ("Delete profile", "Xóa hồ sơ"),
    ("Always", "Luôn luôn"),
    ("When conditions match", "Khi điều kiện khớp"),
    ("Off", "Tắt"),
    ("Always apply", "Luôn áp dụng"),
    ("Apply when matched", "Áp dụng khi khớp"),
    ("Ask to execute", "Hỏi trước khi thực hiện"),
    ("Only within time window", "Chỉ trong khoảng thời gian"),
    ("Any time", "Bất kỳ lúc nào"),
    ("Execution delay", "Độ trễ thực hiện"),
    ("At opening", "Khi mở"),
    ("Closing conditions", "Điều kiện khi đóng"),
    (
        "Match any selected condition",
        "Khớp bất kỳ điều kiện đã chọn",
    ),
    ("Any book", "Bất kỳ sách nào"),
    ("Selected", "Đã chọn"),
    ("Closing screen orientation", "Hướng màn hình khi đóng"),
    ("Opening screen orientation", "Hướng màn hình khi mở"),
    ("Preferred opening orientation", "Hướng ưu tiên khi mở"),
    ("Book metadata contains", "Siêu dữ liệu sách chứa"),
    ("File path contains", "Đường dẫn tệp chứa"),
    ("Folder path contains", "Đường dẫn thư mục chứa"),
    ("Book is in a collection", "Sách nằm trong bộ sưu tập"),
    ("Only for new books", "Chỉ cho sách mới"),
    ("Clear conditions", "Xóa các điều kiện"),
    ("Follow Launcher", "Theo Launcher"),
    ("Upright", "Chiều dọc"),
    ("Upside down", "Đảo ngược"),
    ("Landscape left", "Ngang trái"),
    ("Landscape right", "Ngang phải"),
    ("Title", "Tên sách"),
    ("Authors", "Tác giả"),
    ("Series", "Bộ sách"),
    ("Series index", "Thứ tự trong bộ"),
    ("Language", "Ngôn ngữ"),
    ("Keywords", "Từ khóa"),
    ("Description", "Mô tả"),
    ("Unavailable", "Không khả dụng"),
    ("Start time", "Giờ bắt đầu"),
    ("End time", "Giờ kết thúc"),
    ("Unset", "Chưa đặt"),
    ("Clear time window", "Xóa khoảng thời gian"),
    ("Hour", "Giờ"),
    ("Minute", "Phút"),
    ("Set time", "Đặt giờ"),
    ("Apply reading profile?", "Áp dụng hồ sơ đọc?"),
    ("Apply", "Áp dụng"),
    ("Prompt", "Ngay khi mở"),
    ("Default", "Mặc định"),
    ("Apply during opening", "Áp dụng trong khi mở sách"),
    ("Apply just after opening", "Áp dụng ngay sau khi mở sách"),
    ("Custom", "Tùy chỉnh"),
    ("Custom delay", "Độ trễ tùy chỉnh"),
    ("Set delay", "Đặt độ trễ"),
    ("Left margin", "Lề trái"),
    ("Right margin", "Lề phải"),
    ("Top margin", "Lề trên"),
    ("Bottom margin", "Lề dưới"),
    ("Horizontal overlap", "Chồng lấn ngang"),
    ("Vertical overlap", "Chồng lấn dọc"),
    ("Excluded", "Đã loại trừ"),
    ("Link top and bottom", "Liên kết lề trên và dưới"),
    ("Linked", "Đã liên kết"),
    ("Independent", "Độc lập"),
    ("Page margins", "Lề trang"),
    ("Left, right, top and bottom", "Trái, phải, trên và dưới"),
    ("Font rendering", "Kết xuất chữ"),
    (
        "Weight, contrast, hinting and kerning",
        "Độ đậm, tương phản, hinting và khoảng cách cặp chữ",
    ),
    ("Book rendering", "Kết xuất sách"),
    (
        "Page mode, alignment, styles and images",
        "Chế độ trang, căn lề, kiểu và ảnh",
    ),
    ("Native", "Nguyên bản"),
    ("Auto", "Tự động"),
    ("Fast", "Nhanh"),
    ("Good", "Tốt"),
    ("Best", "Tốt nhất"),
    ("On", "Bật"),
    ("Original", "Gốc"),
    ("Inverted", "Đảo màu"),
    ("Page turns", "Lật trang"),
    ("Scrolling", "Cuộn"),
    ("One page", "Một trang"),
    ("Publisher", "Nhà xuất bản"),
    ("Start", "Đầu dòng"),
    ("Center", "Giữa"),
    ("Justify", "Căn đều"),
    ("None", "Không"),
    ("Traditional", "Truyền thống"),
    ("Apply on read timer expiry", "Áp dụng khi hết giờ đọc"),
    ("Choose a saved zoom mode", "Chọn chế độ thu phóng đã lưu"),
    ("Current book", "Sách hiện tại"),
    ("Current custom zoom", "Mức thu phóng tùy chỉnh hiện tại"),
    ("Current folder", "Thư mục hiện tại"),
    ("Facing pages are enabled", "Đang bật trang đối diện"),
    ("Fit axis", "Trục vừa khít"),
    ("Page overlap styles", "Kiểu chồng lấn trang"),
    (
        "Tile and manual zoom require single-page mode",
        "Thu phóng theo ô và thủ công yêu cầu chế độ một trang",
    ),
    ("Zoom and fit", "Thu phóng và vừa trang"),
    ("Zoom to", "Thu phóng đến"),
];

// Fixed hidden-flow controls; stored positions and marker identities stay untouched.
const HIDDEN_FLOW_LABELS: &[(&str, &str)] = &[
    ("Custom hidden flows", "Luồng ẩn tùy chỉnh"),
    ("Edit in Page browser", "Sửa trong Duyệt trang"),
    ("On", "Bật"),
    ("Off", "Tắt"),
    ("Page browser", "Duyệt trang"),
    (
        "Hold a page to mark a flow boundary",
        "Nhấn giữ một trang để đánh dấu ranh giới luồng",
    ),
    ("Mark current page", "Đánh dấu trang hiện tại"),
    ("Clear inactive markers", "Xóa dấu không hoạt động"),
    ("Clear all markers", "Xóa mọi dấu"),
    ("Start hidden flow", "Bắt đầu luồng ẩn"),
    ("Restart regular flow", "Bắt đầu lại luồng thường"),
    ("Location unavailable", "Vị trí không khả dụng"),
    ("Clear inactive markers?", "Xóa dấu không hoạt động?"),
    (
        "Remove boundaries that currently have no effect. Other boundaries and your source book stay intact.",
        "Xóa các ranh giới hiện không có tác dụng. Các ranh giới khác và sách nguồn giữ nguyên.",
    ),
    ("Clear inactive", "Xóa dấu không hoạt động"),
    ("Clear custom hidden flows?", "Xóa luồng ẩn tùy chỉnh?"),
    (
        "Remove all custom flow boundaries for this book. You can create new boundaries from Page browser.",
        "Xóa mọi ranh giới luồng tùy chỉnh của sách này. Có thể tạo ranh giới mới trong Duyệt trang.",
    ),
    ("Clear markers", "Xóa dấu"),
    ("Flow boundary", "Ranh giới luồng"),
    (
        "Removing this marker joins the page to the preceding reading flow.",
        "Xóa dấu này sẽ nối trang vào luồng đọc trước đó.",
    ),
    ("Remove marker", "Xóa dấu"),
    (
        "Resume the regular reading flow from this page.",
        "Tiếp tục luồng đọc thường từ trang này.",
    ),
    (
        "Skip this page and following pages during regular reading. Links and Contents can still open them.",
        "Bỏ qua trang này và các trang sau khi đọc thường. Liên kết và Mục lục vẫn mở được các trang này.",
    ),
    ("Cancel", "Hủy"),
];

// Fixed book-archive controls; filenames and source/destination paths stay untouched.
const BOOK_ARCHIVE_LABELS: &[(&str, &str)] = &[
    ("Move current book", "Di chuyển sách hiện tại"),
    ("Copy current book", "Sao chép sách hiện tại"),
    ("Archive folder", "Thư mục lưu trữ"),
    ("Go to archive folder", "Mở thư mục lưu trữ"),
    ("Go to last source folder", "Mở thư mục nguồn trước đó"),
    (
        "Open the folder used before the last move",
        "Mở thư mục đã dùng trước lần di chuyển gần nhất",
    ),
    (
        "Choose a folder in Documents",
        "Chọn một thư mục trong Documents",
    ),
    ("Move this book?", "Di chuyển sách này?"),
    ("Move book", "Di chuyển sách"),
    ("Copy this book?", "Sao chép sách này?"),
    ("Copy book", "Sao chép sách"),
    ("Cancel", "Hủy"),
    ("From", "Từ"),
    ("To", "Đến"),
    ("Use this folder", "Dùng thư mục này"),
    ("Up", "Lên"),
];

// KOReader's collection tools; collection names and book titles stay untouched.
const COLLECTION_LABELS: &[(&str, &str)] = &[
    ("Collection options", "Tùy chọn bộ sưu tập"),
    ("Arrange books", "Sắp xếp sách"),
    ("Select books", "Chọn sách"),
    ("Copy to collection", "Sao chép vào bộ sưu tập"),
    ("Move to collection", "Chuyển sang bộ sưu tập"),
    ("Connected folders", "Thư mục liên kết"),
    ("Arrange collections", "Sắp xếp bộ sưu tập"),
    (
        "Moving · tap where it goes",
        "Đang chuyển · chạm vào chỗ cần đặt",
    ),
    ("Sort books", "Sắp xếp theo"),
    ("Manual order", "Thứ tự tự đặt"),
    ("Title", "Tên sách"),
    ("Author", "Tác giả"),
    ("Recently read", "Đọc gần đây"),
    ("Add books from a folder", "Thêm sách từ một thư mục"),
    ("Select all or none", "Chọn tất cả hoặc không"),
    (
        "Remove selected from collection",
        "Xóa sách đã chọn khỏi bộ sưu tập",
    ),
    (
        "Copy selected to a collection",
        "Sao chép sách đã chọn vào bộ sưu tập",
    ),
    (
        "Move selected to a collection",
        "Chuyển sách đã chọn sang bộ sưu tập",
    ),
    ("Connect a folder", "Liên kết một thư mục"),
    ("Tap to disconnect", "Chạm để bỏ liên kết"),
    ("Open by default", "Mở mặc định"),
    ("File type to add", "Loại tệp được thêm"),
    ("Series filter", "Lọc theo bộ sách"),
    ("Language filter", "Lọc theo ngôn ngữ"),
    ("Keyword filter", "Lọc theo từ khóa"),
    ("All", "Tất cả"),
    ("Rating", "Đánh giá"),
    ("Keywords", "Từ khóa"),
    ("Series", "Bộ sách"),
    ("Reading progress", "Tiến độ đọc"),
    ("Show books", "Hiện sách"),
    ("Author filter", "Lọc theo tác giả"),
    ("All authors", "Mọi tác giả"),
    ("Reset all filters", "Bỏ mọi bộ lọc"),
    ("On", "Bật"),
    (
        "On · Open collections shows this collection",
        "Bật · Mở bộ sưu tập sẽ hiện bộ này",
    ),
    ("Off", "Tắt"),
    ("Selected", "Đã chọn"),
];

// KOReader's file search options; queries and folder names stay untouched.
const FILE_SEARCH_LABELS: &[(&str, &str)] = &[
    (
        "Search current folder only",
        "Chỉ tìm trong thư mục hiện tại",
    ),
    ("Include subfolders", "Bao gồm thư mục con"),
    ("Case sensitive", "Phân biệt chữ hoa"),
    (
        "Also search in book metadata",
        "Tìm cả trong thông tin sách",
    ),
    ("Wildcards", "Ký tự đại diện"),
    (
        "? one character, * any characters, * alone shows all",
        "? một ký tự, * nhiều ký tự, chỉ * để hiện tất cả",
    ),
    ("Last file search results", "Kết quả tìm tệp lần trước"),
    ("Search options", "Tùy chọn tìm kiếm"),
    ("Current folder", "Thư mục hiện tại"),
    ("All of Documents", "Toàn bộ Documents"),
];

// KOReader's bottom-menu holds: option help and "Set default … to …?".
const OPTION_DEFAULT_LABELS: &[(&str, &str)] = &[
    ("Set default", "Đặt mặc định"),
    (
        "Set default {option} to {value}?",
        "Đặt {value} làm mặc định cho {option}?",
    ),
    ("Current value:", "Giá trị hiện tại:"),
    ("Default value:", "Giá trị mặc định:"),
    (
        "This option has no further description.",
        "Tùy chọn này không có mô tả thêm.",
    ),
    (
        "Default saved for new books",
        "Đã lưu mặc định cho sách mới",
    ),
    (
        "Default saved; this folder's own defaults still apply here",
        "Đã lưu mặc định; mặc định riêng của thư mục này vẫn áp dụng ở đây",
    ),
    (
        "The reading font {font} provides these weights: {weights}.",
        "Phông đọc {font} có các độ đậm: {weights}.",
    ),
    ("Thin", "Rất mảnh"),
    ("Extra-light", "Siêu nhạt"),
    ("Light", "Nhạt"),
    ("Regular", "Thường"),
    ("Medium", "Vừa"),
    ("Semi-bold", "Hơi đậm"),
    ("Bold", "Đậm"),
    ("Extra-bold", "Rất đậm"),
    ("Black", "Đậm nhất"),
    ("Set as default", "Đặt làm mặc định"),
    ("Cancel", "Hủy"),
    ("Done", "Xong"),
];

// Confirmation sheets (KOReader's ConfirmBox titles and buttons).
const CONFIRM_PROMPT_LABELS: &[(&str, &str)] = &[
    (
        "Clear history of deleted files?",
        "Xóa lịch sử của tệp đã xóa?",
    ),
    ("Clear", "Xóa"),
    ("Cancel", "Hủy"),
    ("OK", "OK"),
    ("Move", "Di chuyển"),
    ("Open previous document", "Mở tài liệu trước"),
    ("Open last document", "Mở tài liệu gần nhất"),
];

// KOReader's History list controls; titles and collection names stay untouched.
const RECENT_HISTORY_LABELS: &[(&str, &str)] = &[
    ("All books", "Tất cả sách"),
    ("Filter", "Lọc"),
    ("Selected", "Đã chọn"),
    ("Remove from history", "Xóa khỏi lịch sử"),
    ("Removed from history", "Đã xóa khỏi lịch sử"),
    (
        "Show file name in Last and Previous",
        "Hiện tên tệp ở Gần nhất và Trước",
    ),
    ("Previous: {file}", "Trước: {file}"),
    ("Last: {file}", "Gần nhất: {file}"),
    (
        "Would you like to open the previous document: {file}?",
        "Bạn có muốn mở tài liệu trước: {file}?",
    ),
    (
        "Would you like to open the last document: {file}?",
        "Bạn có muốn mở tài liệu gần nhất: {file}?",
    ),
    ("Deleted", "Đã xóa"),
    (
        "Clear history of deleted files",
        "Xóa lịch sử của tệp đã xóa",
    ),
    (
        "Their reading data is kept.",
        "Dữ liệu đọc của chúng vẫn được giữ.",
    ),
    ("Shorten date/time", "Rút gọn ngày giờ"),
    (
        "Auto-remove deleted items from history",
        "Tự xóa mục đã xóa khỏi lịch sử",
    ),
    (
        "Books whose files are gone leave History",
        "Sách không còn tệp sẽ rời khỏi lịch sử",
    ),
    ("1 book", "1 cuốn"),
    ("{count} books", "{count} cuốn"),
    ("Freeze finished books", "Giữ nguyên sách đã đọc xong"),
    (
        "Reopening a finished book keeps its place and date",
        "Mở lại sách đã đọc xong vẫn giữ vị trí và ngày",
    ),
    ("Bookmarks and highlights", "Dấu trang và đoạn tô sáng"),
    ("Export highlights", "Xuất đoạn tô sáng"),
];

// KOReader's per-book Reset; file paths stay untouched.
const BOOK_RESET_LABELS: &[(&str, &str)] = &[
    ("Reset", "Đặt lại"),
    (
        "Forget this book's settings, cover or metadata",
        "Quên cài đặt, bìa hoặc thông tin của sách này",
    ),
    (
        "Information will be permanently lost.",
        "Thông tin sẽ bị mất vĩnh viễn.",
    ),
    (
        "Settings, progress, bookmarks, highlights, notes",
        "Cài đặt, tiến độ, dấu trang, tô sáng, ghi chú",
    ),
    ("Custom cover image", "Ảnh bìa tùy chỉnh"),
    ("Custom book metadata", "Thông tin sách tùy chỉnh"),
    ("Nothing saved", "Chưa lưu gì"),
    ("Book reset", "Đã đặt lại sách"),
];

// Fixed book-shortcut controls; user names, paths and identities stay untouched.
const BOOK_SHORTCUT_LABELS: &[(&str, &str)] = &[
    ("New shortcut", "Lối tắt mới"),
    ("Folder action", "Hành động với thư mục"),
    ("Browse folder", "Duyệt thư mục"),
    ("Open last-read book", "Mở sách đọc gần nhất"),
    ("Unavailable", "Không khả dụng"),
    ("Book", "Sách"),
    ("Folder", "Thư mục"),
    ("Add this folder", "Thêm thư mục này"),
    ("Up one folder", "Lên một thư mục"),
    ("Selected", "Đã chọn"),
    ("Include subfolders", "Bao gồm thư mục con"),
    ("Show marker in file list", "Hiện dấu trong danh sách tệp"),
    ("Rename shortcut", "Đổi tên lối tắt"),
    ("Remove shortcut", "Xóa lối tắt"),
    ("Added to folder shortcuts", "Đã thêm vào lối tắt thư mục"),
    ("Empty uses the folder name", "Để trống sẽ dùng tên thư mục"),
    ("Save", "Lưu"),
];

// Fixed footnote font editor text; font values and ranges stay untouched.
const FOOTNOTE_FONT_LABELS: &[(&str, &str)] = &[
    ("Relative", "Tương đối"),
    ("Fixed", "Cố định"),
    (
        "Offset from -10 to +5 pixels",
        "Độ lệch từ -10 đến +5 pixel",
    ),
    ("Fixed size from 12 to 255", "Cỡ cố định từ 12 đến 255"),
    (
        "Enter a whole-number offset from -10 to +5",
        "Nhập độ lệch nguyên từ -10 đến +5",
    ),
    (
        "Enter a whole number from 12 to 255",
        "Nhập số nguyên từ 12 đến 255",
    ),
    ("Set", "Đặt"),
];

// Fixed metadata-save/archive settings; archive paths and saved content stay untouched.
const METADATA_SETTINGS_LABELS: &[(&str, &str)] = &[
    (
        "Saves when you close the book or the Kindle sleeps",
        "Lưu khi bạn đóng sách hoặc Kindle ngủ",
    ),
    (
        "Saves after each change, such as a bookmark or a highlight",
        "Lưu sau mỗi thay đổi, như dấu trang hoặc đánh dấu",
    ),
    (
        "Saves at this interval while you read, and on close or sleep",
        "Lưu theo khoảng này khi bạn đọc, và khi đóng hoặc ngủ",
    ),
    ("About saving reading data", "Về việc lưu dữ liệu đọc"),
    (
        "Frequent saves write to storage more often. Reader replaces each file in one step, so a crash keeps the previous save.",
        "Lưu thường xuyên sẽ ghi vào bộ nhớ nhiều hơn. Reader thay mỗi tệp trong một bước, nên khi gặp sự cố vẫn giữ được lần lưu trước.",
    ),
    ("On close or sleep", "Khi đóng sách hoặc ngủ"),
    ("Every 5 minutes", "Mỗi 5 phút"),
    ("Every 15 minutes", "Mỗi 15 phút"),
    ("Every 30 minutes", "Mỗi 30 phút"),
    ("Every 60 minutes", "Mỗi 60 phút"),
    ("After each change", "Sau mỗi thay đổi"),
    ("Selected", "Đã chọn"),
    ("About the archive", "Giới thiệu kho lưu trữ"),
    (
        "Save a separate copy of a book’s reading data",
        "Lưu một bản riêng dữ liệu đọc của sách",
    ),
    ("Archive folder", "Thư mục lưu trữ"),
    (
        "Choose a folder in Documents",
        "Chọn một thư mục trong Documents",
    ),
    (
        "Save metadata on book close",
        "Lưu siêu dữ liệu khi đóng sách",
    ),
    (
        "Save metadata before deleting",
        "Lưu siêu dữ liệu trước khi xóa",
    ),
    ("Archived books", "Sách đã lưu trữ"),
    (
        "View saved positions, bookmarks and highlights",
        "Xem vị trí, dấu trang và phần tô sáng đã lưu",
    ),
    ("On", "Bật"),
    ("Off", "Tắt"),
    ("Saved on close", "Đã lưu khi đóng sách"),
    ("Saved before deletion", "Đã lưu trước khi xóa"),
    ("Remove saved copy", "Xóa bản đã lưu"),
    (
        "Keep the book and its live reading data",
        "Giữ sách và dữ liệu đọc hiện tại",
    ),
    ("Bookmark", "Dấu trang"),
    (
        "The archive keeps settings, reading position, notes and highlights. Open a matching edition to recover its saved data. The original book stays where it is.",
        "Kho lưu cài đặt, vị trí đọc, ghi chú và phần tô sáng. Mở đúng phiên bản sách để khôi phục dữ liệu đã lưu. Sách gốc vẫn ở vị trí cũ.",
    ),
    ("Done", "Xong"),
    ("Restore book metadata?", "Khôi phục siêu dữ liệu sách?"),
    (
        "Restore progress, settings and marks.\nStart fresh removes the saved copy.",
        "Khôi phục tiến độ, cài đặt và đánh dấu.\nBắt đầu mới sẽ xóa bản đã lưu.",
    ),
    ("Restore", "Khôi phục"),
    ("Remove this saved copy?", "Xóa bản đã lưu này?"),
    (
        "The book and its current reading data stay in your Library.",
        "Sách và dữ liệu đọc hiện tại vẫn ở trong Thư viện.",
    ),
    ("Remove", "Xóa"),
    ("Move metadata archive?", "Di chuyển kho siêu dữ liệu?"),
    (
        "Merge saved reading data into this folder.\nKeep the newest dated copy of each edition.",
        "Hợp nhất dữ liệu đọc đã lưu vào thư mục này.\nGiữ bản có ngày mới nhất của từng phiên bản.",
    ),
    ("Move", "Di chuyển"),
    ("Start fresh", "Bắt đầu mới"),
    ("Cancel", "Hủy"),
];

// Fixed vocabulary-review controls; user words, book names and schedules stay untouched.
const VOCABULARY_SETTINGS_LABELS: &[(&str, &str)] = &[
    ("Review options", "Tùy chọn ôn tập"),
    ("Due for review", "Đến hạn ôn tập"),
    ("All scheduled words", "Mọi từ đã lên lịch"),
    ("Find a word", "Tìm một từ"),
    ("Go to page", "Đến trang"),
    ("Page number", "Số trang"),
    ("Go", "Đến"),
    ("Clear search", "Xóa tìm kiếm"),
    ("Show due words only", "Chỉ hiện từ đến hạn"),
    (
        "Add dictionary lookups automatically",
        "Tự thêm từ tra trong từ điển",
    ),
    ("Save reading context", "Lưu ngữ cảnh đọc"),
    ("On", "Bật"),
    ("Off", "Tắt"),
    ("Filter by book", "Lọc theo sách"),
    ("Add virtual book", "Thêm sách ảo"),
    (
        "Virtual book · Hold to rename",
        "Sách ảo · Nhấn giữ để đổi tên",
    ),
    ("Go to vocabulary page", "Đến trang từ vựng"),
    (
        "Reset all review progress",
        "Đặt lại toàn bộ tiến độ ôn tập",
    ),
    ("Clear all words", "Xóa toàn bộ từ vựng"),
    ("Import KOReader vocabulary", "Nhập từ vựng KOReader"),
    (
        "Copy a closed vocabulary_builder.sqlite3 to Documents",
        "Sao chép tệp vocabulary_builder.sqlite3 đã đóng vào Documents",
    ),
    (
        "Import a closed KOReader vocabulary database",
        "Nhập cơ sở dữ liệu từ vựng KOReader đã đóng",
    ),
    (
        "Copy vocabulary_builder.sqlite3 from KOReader settings to Documents first",
        "Trước tiên hãy sao chép vocabulary_builder.sqlite3 từ cài đặt KOReader vào Documents",
    ),
    ("Preview database", "Xem trước cơ sở dữ liệu"),
    ("Browse Documents", "Duyệt Documents"),
    ("Database", "Cơ sở dữ liệu"),
    ("New words", "Từ mới"),
    ("Book titles", "Tên sách"),
    ("Words to skip", "Từ sẽ bỏ qua"),
    ("SQLite schema version", "Phiên bản lược đồ SQLite"),
    ("Import words and titles", "Nhập từ và tên sách"),
    ("Preview another database", "Xem trước cơ sở dữ liệu khác"),
    (
        "No SQLite databases in this folder",
        "Không có cơ sở dữ liệu SQLite trong thư mục này",
    ),
    ("SQLite database", "Cơ sở dữ liệu SQLite"),
    (
        "Some entries are hidden by the folder limit",
        "Một số mục bị ẩn do giới hạn thư mục",
    ),
    ("Up", "Lên thư mục trên"),
    (
        "Remove saved words and review data",
        "Xóa từ đã lưu và dữ liệu ôn tập",
    ),
    ("Dictionary lookup", "Tra từ điển"),
    ("Current source", "Nguồn hiện tại"),
    ("Move this word here", "Chuyển từ này đến đây"),
    (
        "Excluded · Hold to rename",
        "Đã loại trừ · nhấn giữ để đổi tên",
    ),
    (
        "Included · Hold to rename",
        "Được bao gồm · nhấn giữ để đổi tên",
    ),
    ("New book title", "Tên sách mới"),
    ("Reading context", "Ngữ cảnh đọc"),
    ("Show definition", "Hiện định nghĩa"),
    ("Quick deletion", "Xóa nhanh"),
    ("On · tap a word to remove it", "Bật · chạm vào từ để xóa"),
    ("Removed:", "Đã xóa:"),
    ("Select all books", "Chọn tất cả sách"),
    ("Deselect all books", "Bỏ chọn tất cả sách"),
    ("Copy word", "Sao chép từ"),
    (
        "Word copied to clipboard.",
        "Đã sao chép từ vào bộ nhớ tạm.",
    ),
    ("Change source book", "Đổi sách nguồn"),
    ("Got it", "Đã nhớ"),
    ("Schedule the next review", "Lên lịch ôn tập tiếp theo"),
    ("Forgot", "Đã quên"),
    ("Review again in 5 minutes", "Ôn tập lại sau 5 phút"),
    ("Undo last review", "Hoàn tác lần ôn tập gần nhất"),
    ("Remove word", "Xóa từ"),
    ("Reset this word's progress", "Đặt lại tiến độ của từ này"),
    ("Change vocabulary book title", "Đổi tên sách từ vựng"),
    ("Move word to book", "Chuyển từ sang sách"),
    ("Book title", "Tên sách"),
    ("Save", "Lưu"),
    ("Word already saved", "Từ đã được lưu"),
    (
        "Keep reviewing, or replace its source and context with this lookup.",
        "Tiếp tục ôn tập, hoặc thay nguồn và ngữ cảnh bằng lần tra cứu này.",
    ),
    ("Replace", "Thay thế"),
    ("Cancel", "Hủy"),
    ("Reset review progress?", "Đặt lại tiến độ ôn tập?"),
    ("Remove this word?", "Xóa từ này?"),
    ("Clear all vocabulary?", "Xóa toàn bộ từ vựng?"),
    (
        "The word and reading context are kept. This word becomes due now.",
        "Giữ từ và ngữ cảnh đọc. Từ này đến hạn ôn ngay.",
    ),
    (
        "Words and reading context are kept. Every word becomes due now.",
        "Giữ các từ và ngữ cảnh đọc. Mọi từ đến hạn ôn ngay.",
    ),
    (
        "This removes the word, its context and its review history. You can save the word again.",
        "Xóa từ, ngữ cảnh và lịch sử ôn tập của từ. Bạn có thể lưu lại từ này.",
    ),
    (
        "All saved words, reading context and review schedules will be removed. Review settings will stay.",
        "Tất cả từ đã lưu, ngữ cảnh đọc và lịch ôn tập sẽ bị xóa. Cài đặt ôn tập vẫn được giữ.",
    ),
    ("Reset", "Đặt lại"),
    ("Remove", "Xóa"),
    ("Clear all", "Xóa tất cả"),
    ("Due now", "Đến hạn ngay"),
    ("Previous", "Trước"),
    ("Next", "Tiếp"),
    ("Folder", "Thư mục"),
];

// Fixed library highlight-export controls; user names and saved paths stay untouched.
const LIBRARY_EXPORT_LABELS: &[(&str, &str)] = &[
    (
        "Export in chosen formats",
        "Xuất theo các định dạng đã chọn",
    ),
    ("Format options", "Tùy chọn định dạng"),
    (
        "Chosen formats, Markdown style and backlinks, JSON checksum",
        "Định dạng đã chọn, kiểu Markdown và liên kết ngược, mã kiểm tra JSON",
    ),
    (
        "Write in chosen formats",
        "Ghi khi xuất các định dạng đã chọn",
    ),
    (
        "Format highlights based on style",
        "Định dạng đoạn tô sáng theo kiểu",
    ),
    ("Export backlinks", "Xuất liên kết ngược"),
    ("Include book MD5 in JSON", "Thêm MD5 của sách vào JSON"),
    ("None", "Không"),
    ("Bold", "Đậm"),
    ("Italic", "Nghiêng"),
    ("Bold italic", "Đậm nghiêng"),
    ("Underline (++)", "Gạch chân (++)"),
    ("Underline (<u> tags)", "Gạch chân (thẻ <u>)"),
    ("Strikethrough", "Gạch ngang"),
    ("Markdown", "Markdown"),
    ("History", "Lịch sử"),
    ("Choose books", "Chọn sách"),
    ("Collections", "Bộ sưu tập"),
    ("Use selected books", "Dùng sách đã chọn"),
    ("Select or clear all", "Chọn hoặc bỏ chọn tất cả"),
    ("Unknown author", "Không rõ tác giả"),
    ("Selected", "Đã chọn"),
    ("Use selected collections", "Dùng bộ sưu tập đã chọn"),
    ("Choose export format", "Chọn định dạng xuất"),
    ("Export settings", "Cài đặt xuất"),
    ("Highlight colors", "Màu tô sáng"),
    ("All colors", "Mọi màu"),
    ("All highlight styles", "Mọi kiểu tô sáng"),
    ("Kindle clippings", "Trích đoạn Kindle"),
    ("Requires all styles and colors", "Cần chọn mọi kiểu và màu"),
    ("Lighten", "Làm sáng"),
    ("Underline", "Gạch chân"),
    ("Strikethrough", "Gạch ngang"),
    ("Invert", "Đảo màu"),
    ("Export saved", "Đã lưu tệp xuất"),
    ("Plain text", "Văn bản thuần"),
    ("Kindle clippings text", "Văn bản trích đoạn Kindle"),
    ("Cancel export", "Hủy xuất"),
];

// Fixed backup-preview controls; component identities, counts and user data stay untouched.
const READING_BACKUP_LABELS: &[(&str, &str)] = &[
    ("Apply backup", "Áp dụng bản sao lưu"),
    (
        "Books and collections · merge",
        "Sách và bộ sưu tập · hợp nhất",
    ),
    ("Saved components", "Các thành phần đã lưu"),
    (
        "New files are selected. Tap an existing component to replace it.",
        "Các tệp mới đã được chọn. Chạm vào thành phần hiện có để thay thế thành phần đó.",
    ),
    (
        "Collections and custom navigation",
        "Bộ sưu tập và điều hướng tùy chỉnh",
    ),
    (
        "Selected · replace existing local data",
        "Đã chọn · thay thế dữ liệu hiện có trên máy",
    ),
    (
        "Skipped · keep existing local data",
        "Bỏ qua · giữ dữ liệu hiện có trên máy",
    ),
    (
        "Selected · add missing local data",
        "Đã chọn · thêm dữ liệu còn thiếu trên máy",
    ),
    (
        "Skipped · leave missing",
        "Bỏ qua · giữ nguyên trạng thái còn thiếu",
    ),
    (
        "Legacy library-only backup",
        "Bản sao lưu cũ chỉ có thư viện",
    ),
    (
        "This file contains no global controls, vocabulary or dated history.",
        "Tệp này không có cài đặt chung, từ vựng hoặc lịch sử có ngày.",
    ),
    (
        "Restore returns to the library tools",
        "Khôi phục đưa bạn về công cụ thư viện",
    ),
    (
        "Your documents and current network accounts are kept.",
        "Tài liệu và tài khoản mạng hiện tại của bạn được giữ lại.",
    ),
    ("Books to merge", "Sách cần hợp nhất"),
    ("saved components to apply", "thành phần đã lưu cần áp dụng"),
    ("New", "Mới"),
    ("already known", "đã biết"),
    (
        "existing positions and settings kept",
        "giữ vị trí và cài đặt hiện có",
    ),
    ("Bookmarks", "Dấu trang"),
    ("highlights", "phần tô sáng"),
    ("Notes", "Ghi chú"),
    ("duplicates", "bản trùng"),
    ("skipped", "đã bỏ qua"),
    ("note conflicts", "xung đột ghi chú"),
    ("Collections", "Bộ sưu tập"),
    ("memberships", "lượt thuộc bộ sưu tập"),
    ("custom chapters", "chương tùy chỉnh"),
    ("flow boundaries", "ranh giới luồng"),
    (
        "Book progress, marks and collections",
        "Tiến độ sách, đánh dấu và bộ sưu tập",
    ),
    ("Reading controls", "Điều khiển đọc"),
    (
        "Custom status bar text",
        "Văn bản thanh trạng thái tùy chỉnh",
    ),
    ("Reading profiles", "Hồ sơ đọc"),
    ("Reading gestures", "Cử chỉ đọc"),
    ("Dictionary preferences", "Tùy chọn từ điển"),
    (
        "Vocabulary and local lookup history",
        "Từ vựng và lịch sử tra cứu trên máy",
    ),
    ("Undated reading totals", "Các tổng số đọc không có ngày"),
    (
        "Daily reading history and calendar",
        "Lịch sử đọc theo ngày và lịch",
    ),
    ("Personal hyphenation rules", "Quy tắc ngắt từ cá nhân"),
    ("Bookmark browser preferences", "Tùy chọn duyệt dấu trang"),
    ("Retained book metadata", "Siêu dữ liệu sách được lưu"),
    ("Read timer preferences", "Tùy chọn hẹn giờ đọc"),
    ("New book defaults", "Mặc định cho sách mới"),
    (
        "User style tweaks and book CSS",
        "Điều chỉnh kiểu người dùng và CSS sách",
    ),
    ("Reading time estimates", "Ước tính thời gian đọc"),
    ("Reading-time estimates", "Ước tính thời gian đọc"),
    ("Reading pace", "Tốc độ đọc"),
];

// Fixed export settings controls; user paths and filename templates stay untouched.
const EXPORT_SETTINGS_LABELS: &[(&str, &str)] = &[
    ("Choose export folder", "Chọn thư mục xuất"),
    ("Reader data / exports", "Dữ liệu Reader / exports"),
    ("Use Reader exports", "Dùng thư mục xuất của Reader"),
    ("Selected", "Đã chọn"),
    ("Default folder", "Thư mục mặc định"),
    ("Export beside the book", "Xuất cạnh tệp sách"),
    (
        "When one book with a source file is exported",
        "Khi xuất một sách có tệp nguồn",
    ),
    ("Use book titles for filenames", "Dùng tên sách làm tên tệp"),
    ("Book title · Field Notes.txt", "Tên sách · Field Notes.txt"),
    (
        "Book ID · 0123456789abcdef.txt",
        "ID sách · 0123456789abcdef.txt",
    ),
    ("Single-book filename", "Tên tệp cho một sách"),
    ("Multiple-book filename", "Tên tệp cho nhiều sách"),
    ("Default name", "Tên mặc định"),
    ("Filename tokens", "Ký hiệu trong tên tệp"),
    ("Use this folder", "Dùng thư mục này"),
    ("Up one folder", "Lên một thư mục"),
    ("Folder", "Thư mục"),
    (
        "Some folders are unavailable",
        "Một số thư mục không khả dụng",
    ),
    ("Title, author, series", "Tên sách, tác giả, bộ sách"),
    (
        "Source filename, full source path",
        "Tên tệp nguồn, đường dẫn đầy đủ của tệp nguồn",
    ),
    (
        "Date (year-month-day), month-day",
        "Ngày (năm-tháng-ngày), tháng-ngày",
    ),
    (
        "Local time (hour:minute), hour-minute-second",
        "Giờ địa phương (giờ:phút), giờ-phút-giây",
    ),
    (
        "Total or last page label, current page label",
        "Nhãn tổng số trang hoặc trang cuối, nhãn trang hiện tại",
    ),
    (
        "Percent read in the book, in the chapter",
        "Phần trăm đã đọc trong sách, trong chương",
    ),
    (
        "Chapter title, pages left in the chapter",
        "Tên chương, số trang còn lại trong chương",
    ),
    (
        "Estimated reading time left in the book, in the chapter",
        "Thời gian đọc ước tính còn lại trong sách, trong chương",
    ),
    (
        "Battery level, battery symbol, footer separator",
        "Mức pin, biểu tượng pin, dấu phân cách chân trang",
    ),
    (
        "Stays literal on its own. %%T writes % followed by the title.",
        "Giữ nguyên khi đứng riêng. %%T ghi % rồi đến tên sách.",
    ),
    (
        "Unknown or unavailable tokens become N-A in filenames.",
        "Ký hiệu không rõ hoặc không khả dụng thành N-A trong tên tệp.",
    ),
    ("Example: %T - %D", "Ví dụ: %T - %D"),
    ("Example: Reading notes %D", "Ví dụ: Reading notes %D"),
    (
        "Save an empty field to use the default name.",
        "Lưu trường trống để dùng tên mặc định.",
    ),
    ("Clear", "Xóa"),
    ("Save", "Lưu"),
    (
        "Enter up to 120 characters on one line",
        "Nhập tối đa 120 ký tự trên một dòng",
    ),
];

// Fixed statistics-reset controls; book names and destructive scopes stay untouched.
const HISTORY_RESET_LABELS: &[(&str, &str)] = &[
    ("Statistics recording is off", "Ghi thống kê đang tắt"),
    (
        "Reset statistics for the current book",
        "Đặt lại thống kê của sách hiện tại",
    ),
    (
        "Reset statistics per book",
        "Đặt lại thống kê theo từng sách",
    ),
    (
        "No other books have statistics",
        "Không có sách nào khác có thống kê",
    ),
    ("No eligible books", "Không có sách đủ điều kiện"),
    (
        "Remove recorded statistics for one book",
        "Xóa thống kê đã ghi của một sách",
    ),
    ("Reset statistics", "Đặt lại thống kê"),
    (
        "Reset statistics for this period",
        "Đặt lại thống kê trong kỳ này",
    ),
    ("Cancel", "Hủy"),
];

// Fixed KOReader statistics-transfer controls; database/book data stay untouched.
const HISTORY_IMPORT_LABELS: &[(&str, &str)] = &[
    (
        "No folders or SQLite databases",
        "Không có thư mục hoặc cơ sở dữ liệu SQLite",
    ),
    (
        "Folder listing reached its limit",
        "Danh sách thư mục đã đạt giới hạn",
    ),
    (
        "Use a closed KOReader database",
        "Dùng cơ sở dữ liệu KOReader đã đóng",
    ),
    (
        "Copy a checkpointed database from KOReader settings to Documents.",
        "Sao chép cơ sở dữ liệu đã được checkpoint từ cài đặt KOReader vào Documents.",
    ),
    ("Preview database", "Xem trước cơ sở dữ liệu"),
    ("Browse Documents", "Duyệt Documents"),
    ("Matched KOReader book", "Sách KOReader khớp"),
    ("Database", "Cơ sở dữ liệu"),
    ("New records", "Bản ghi mới"),
    ("Reading dates", "Ngày đọc"),
    ("Skipped records", "Bản ghi bị bỏ qua"),
    ("Import records", "Nhập bản ghi"),
    (
        "Reading history cannot store these records",
        "Lịch sử đọc không thể lưu các bản ghi này",
    ),
    ("Preview again", "Xem trước lại"),
];

// Calendar month editor fixed labels; typed months and date validation stay untouched.
const HISTORY_MONTH_LABELS: &[(&str, &str)] = &[
    ("Enter month", "Nhập tháng"),
    ("Cancel", "Hủy"),
    ("Clear", "Xóa"),
    (
        "Use YYYY-MM with a month from 01 to 12",
        "Dùng YYYY-MM với tháng từ 01 đến 12",
    ),
    ("Go to month", "Đến tháng"),
];

// Calendar and day-timeline chrome only; recorded data and book titles stay untouched.
const HISTORY_TIMELINE_LABELS: &[(&str, &str)] = &[
    ("Reading calendar", "Lịch đọc"),
    ("Reading timeline", "Dòng thời gian đọc"),
    ("Back", "Quay lại"),
    ("Summary", "Tổng quan"),
    ("Daily history", "Lịch sử theo ngày"),
    ("Today", "Hôm nay"),
    ("Settings", "Cài đặt"),
    ("All books", "Tất cả sách"),
    ("Sun", "CN"),
    ("Mon", "T2"),
    ("Tue", "T3"),
    ("Wed", "T4"),
    ("Thu", "T5"),
    ("Fri", "T6"),
    ("Sat", "T7"),
    (
        "No recorded reading in this day.",
        "Không có lượt đọc được ghi trong ngày này.",
    ),
    ("Earlier sessions", "Phiên trước"),
    ("Later sessions", "Phiên sau"),
];

// Fixed weekly-reading progress controls; calculated values and dates stay untouched.
const HISTORY_PROGRESS_LABELS: &[(&str, &str)] = &[
    ("Reading progress", "Tiến độ đọc"),
    ("Close", "Đóng"),
    (
        "No reading recorded in the last week.",
        "Không có lượt đọc được ghi trong tuần qua.",
    ),
    ("Last week", "Tuần qua"),
    ("Total pages", "Tổng số trang"),
    ("Total time", "Tổng thời gian"),
    ("Pages per day", "Trang mỗi ngày"),
    ("Time per day", "Thời gian mỗi ngày"),
    ("Week progress", "Tiến độ trong tuần"),
    ("Session", "Phiên"),
    ("Today", "Hôm nay"),
    ("Pages", "Trang"),
    ("Time", "Thời gian"),
];

// Fixed statistics report controls; book titles and recorded values stay untouched.
const HISTORY_REPORT_LABELS: &[(&str, &str)] = &[
    ("Book filter", "Lọc theo sách"),
    ("All books", "Tất cả sách"),
    ("Books by week", "Sách theo tuần"),
    ("Books by month", "Sách theo tháng"),
    ("Last week", "Tuần qua"),
    ("Last month by day", "Tháng qua theo ngày"),
    ("Last year by day", "Năm qua theo ngày"),
    ("Last year by week", "Năm qua theo tuần"),
    ("All stats by month", "Mọi thống kê theo tháng"),
    (
        "No dated reading sessions yet",
        "Chưa có phiên đọc ghi ngày",
    ),
    (
        "Hold a book to reset its time in this period",
        "Nhấn giữ sách để đặt lại thời gian của sách trong kỳ này",
    ),
    ("Recorded reading time", "Thời gian đọc đã ghi"),
    ("Distinct reading screens", "Số màn hình đọc khác nhau"),
    ("Chapter reading time", "Thời gian đọc theo chương"),
    ("Chapter", "Chương"),
    ("Edition", "Ấn bản"),
    (
        "Fixed pages or older sessions",
        "Trang cố định hoặc phiên đọc cũ",
    ),
    ("Continue reading", "Tiếp tục đọc"),
    (
        "No reading sessions in this report",
        "Không có phiên đọc trong báo cáo này",
    ),
    ("Total time spent reading", "Tổng thời gian đọc"),
    (
        "Hold a book to reset its reading time for this day",
        "Nhấn giữ sách để đặt lại thời gian đọc của sách trong ngày này",
    ),
    ("All recorded sessions", "Mọi phiên đã ghi"),
];

// Fixed statistics summary controls only; book titles and recorded values stay untouched.
const HISTORY_SUMMARY_LABELS: &[(&str, &str)] = &[
    ("All books", "Tất cả sách"),
    ("Choose books", "Chọn sách"),
    ("Recorded reading time", "Thời gian đọc đã ghi"),
    ("Distinct reading screens", "Số màn hình đọc khác nhau"),
    (
        "Page time, capped per screen",
        "Thời gian trang, giới hạn theo màn hình",
    ),
    (
        "Earlier screen time · undated",
        "Thời gian màn hình trước đây · không có ngày",
    ),
    (
        "Uncertain clock · undated",
        "Đồng hồ không chắc chắn · không có ngày",
    ),
    ("Daily history", "Lịch sử theo ngày"),
    ("Time range", "Khoảng thời gian"),
    ("Reading progress", "Tiến độ đọc"),
    ("Calendar", "Lịch"),
    ("Today's timeline", "Dòng thời gian hôm nay"),
    ("Statistics settings", "Cài đặt thống kê"),
    ("Import KOReader statistics", "Nhập thống kê KOReader"),
    ("Continue reading", "Tiếp tục đọc"),
    (
        "Resume this book's saved position",
        "Tiếp tục từ vị trí đã lưu của sách này",
    ),
];

// Fixed reading-statistics settings; recorded data and destructive reset prompts stay untouched.
const HISTORY_SETTINGS_LABELS: &[(&str, &str)] = &[
    ("Reading statistics", "Thống kê đọc"),
    ("On", "Bật"),
    ("Off", "Tắt"),
    ("Read page duration limits", "Giới hạn thời gian đọc trang"),
    (
        "Freeze finished books",
        "Ngừng ghi thống kê sách đã đọc xong",
    ),
    ("Hourly histogram", "Biểu đồ theo giờ"),
    ("Browse future months", "Duyệt các tháng tương lai"),
    ("Reset statistics", "Đặt lại thống kê"),
    (
        "Visit filters apply to new reading",
        "Bộ lọc lượt đọc áp dụng cho lần đọc mới",
    ),
    (
        "Quick skims are ignored. Rereads retain their own sessions.",
        "Bỏ qua các lượt đọc lướt nhanh. Lần đọc lại giữ các phiên riêng.",
    ),
    ("Minimum", "Tối thiểu"),
    ("Maximum", "Tối đa"),
    (
        "Cap visits above the maximum. Otherwise, skip visits below the minimum.",
        "Giới hạn lượt đọc vượt mức tối đa. Nếu không, bỏ qua lượt đọc dưới mức tối thiểu.",
    ),
    ("Defaults", "Mặc định"),
    ("Cancel", "Hủy"),
    ("Apply", "Áp dụng"),
    ("Use value", "Dùng giá trị"),
    ("Delete", "Xóa"),
];

// Fixed controls and validation messages in the personal book-review editor.
// The review entered by the reader is user content and must never be translated.
const BOOK_REVIEW_LABELS: &[(&str, &str)] = &[
    ("Book rating and review", "Đánh giá và nhận xét sách"),
    ("Back", "Quay lại"),
    (
        "Tap a selected star again to clear the rating.",
        "Chạm lại ngôi sao đã chọn để xóa đánh giá.",
    ),
    ("Cancel", "Hủy"),
    ("Save", "Lưu"),
    ("Review", "Nhận xét"),
    (
        "Open the book review editor first",
        "Hãy mở trình chỉnh sửa đánh giá sách trước.",
    ),
    (
        "The review exceeds the saved note size limit",
        "Nhận xét vượt quá giới hạn kích thước ghi chú đã lưu.",
    ),
    (
        "Book details are no longer available",
        "Không còn thông tin chi tiết về sách.",
    ),
    ("Book state unavailable", "Không tìm thấy dữ liệu sách."),
];

const READING_ACTION_FEEDBACK: &[(&str, &str)] = &[(
    "This action isn't available in the current reading view",
    "Tác vụ này không khả dụng trong chế độ đọc hiện tại",
)];

// Fixed reading-statistics calendar settings; dates and recorded data are untouched.
const HISTORY_CALENDAR_LABELS: &[(&str, &str)] = &[
    ("Calendar week starts", "Tuần trong lịch bắt đầu vào"),
    ("Books per calendar day", "Số sách mỗi ngày trên lịch"),
    ("Sunday", "Chủ nhật"),
    ("Monday", "Thứ hai"),
    ("Tuesday", "Thứ ba"),
    ("Wednesday", "Thứ tư"),
    ("Thursday", "Thứ năm"),
    ("Friday", "Thứ sáu"),
    ("Saturday", "Thứ bảy"),
    (
        "Daily timeline starts at",
        "Dòng thời gian mỗi ngày bắt đầu lúc",
    ),
    (
        "Also use in calendar view",
        "Cũng áp dụng cho chế độ xem lịch",
    ),
    ("On", "Bật"),
    ("Off", "Tắt"),
    ("Selected", "Đã chọn"),
    (
        "Start after midnight to keep late-night reading with the previous evening.",
        "Bắt đầu sau nửa đêm để tính việc đọc khuya vào buổi tối hôm trước.",
    ),
    ("Hour", "Giờ"),
    ("Minute", "Phút"),
    ("Cancel", "Hủy"),
    ("Set time", "Đặt giờ"),
];

// Annotation-transfer settings only; folder paths and import previews stay untouched.
const ANNOTATION_EXCHANGE_LABELS: &[(&str, &str)] = &[
    ("Annotations imported", "Đã nhập chú thích"),
    (
        "Annotations imported; transfer cleanup could not be verified",
        "Đã nhập chú thích; không thể xác minh việc dọn bản chuyển",
    ),
    (
        "Annotation transfer found · open Navigation to review",
        "Đã tìm thấy bản chuyển chú thích · mở Điều hướng để xem",
    ),
    (
        "Export annotations on book closing",
        "Xuất chú thích khi đóng sách",
    ),
    (
        "Save a local KOReader transfer when the book closes",
        "Lưu bản chuyển KOReader trên máy khi đóng sách",
    ),
    (
        "Keep all annotations on import",
        "Giữ mọi chú thích khi nhập",
    ),
    (
        "Keep older local marks missing from the transfer",
        "Giữ các đánh dấu cũ trên máy không có trong bản chuyển",
    ),
    ("Export / import folder", "Thư mục xuất / nhập"),
    ("Book metadata folder", "Thư mục siêu dữ liệu sách"),
    ("Use book metadata folder", "Dùng thư mục siêu dữ liệu sách"),
    (
        "The book’s adjacent .sdr folder",
        "Thư mục .sdr cạnh tệp sách",
    ),
    ("Import annotation transfer", "Nhập bản chuyển chú thích"),
    (
        "Review changes to bookmarks, highlights and notes",
        "Xem lại thay đổi đối với dấu trang, phần tô sáng và ghi chú",
    ),
    ("Export annotation transfer", "Xuất bản chuyển chú thích"),
    (
        "Save a KOReader .annotations.lua file for this book",
        "Lưu tệp KOReader .annotations.lua cho sách này",
    ),
];

// Fixed typography settings labels; publisher mode names remain unchanged.
const TYPOGRAPHY_SETTINGS_LABELS: &[(&str, &str)] = &[
    ("Use default", "Dùng mặc định"),
    ("Selected", "Đã chọn"),
    ("Chapter first", "Chương trước"),
    ("Whole book first", "Toàn bộ sách trước"),
    (
        "Read the edited chapter while the page index builds",
        "Đọc chương đã chỉnh trong khi tạo chỉ mục trang",
    ),
    (
        "Keep the old page until all supported chapters are ready",
        "Giữ trang cũ đến khi mọi chương được hỗ trợ đã sẵn sàng",
    ),
    ("Default for EPUBs", "Mặc định cho EPUB"),
    (
        "Chapter first for this layout",
        "Dùng chương trước cho bố cục này",
    ),
    (
        "Whole book first needs a bounded horizontal text EPUB or CHM",
        "Toàn bộ sách trước cần EPUB hoặc CHM văn bản ngang có kích thước giới hạn",
    ),
    ("Cancel preparation", "Hủy chuẩn bị"),
    ("For new horizontal EPUBs", "Cho EPUB ngang mới"),
    (
        "Complex layouts may use Reader’s established layout",
        "Bố cục phức tạp có thể dùng bố cục hiện có của Reader",
    ),
    ("Reader’s established layout", "Bố cục hiện có của Reader"),
    (
        "Separate margins and empty breaks",
        "Lề tách biệt và ngắt trống",
    ),
    ("Joined margins and inline boxes", "Lề gộp và hộp nội dòng"),
    (
        "Float wrapping and text-sized boxes",
        "Bao quanh phần tử nổi và hộp theo cỡ chữ",
    ),
    (
        "Publisher sizes and signed margins",
        "Kích thước của nhà xuất bản và lề có dấu",
    ),
];

// Fixed scrolling submenu labels; the chosen method and delay remain unchanged.
const SCROLLING_SETTINGS_LABELS: &[(&str, &str)] = &[
    ("Classic scrolling", "Cuộn cổ điển"),
    ("Turbo scrolling", "Cuộn tăng tốc"),
    ("On-release scrolling", "Cuộn khi nhấc tay"),
    (
        "Move the page with your finger",
        "Di chuyển trang theo ngón tay",
    ),
    (
        "Move farther as your finger moves away from its starting point",
        "Di chuyển xa hơn khi ngón tay ra xa điểm bắt đầu",
    ),
    (
        "Move the page when you lift your finger",
        "Di chuyển trang khi bạn nhấc ngón tay",
    ),
    ("Selected", "Đã chọn"),
    ("Activation delay", "Độ trễ kích hoạt"),
];

// Fixed navigation settings and Back policies; stored choices are unchanged.
const NAVIGATION_SETTINGS_LABELS: &[(&str, &str)] = &[
    (
        "Add opening page to location history",
        "Thêm trang mở vào lịch sử vị trí",
    ),
    (
        "Uses your saved place when reopening a book",
        "Dùng vị trí đã lưu khi mở lại sách",
    ),
    ("Skim dialog position", "Vị trí cửa sổ đọc lướt"),
    ("Top", "Trên"),
    ("Center", "Giữa"),
    ("Bottom", "Dưới"),
    ("Selected", "Đã chọn"),
    ("Assign a Back gesture", "Gán cử chỉ Quay lại"),
    (
        "Choose a gesture, then Back (navigation settings)",
        "Chọn một cử chỉ, rồi chọn Quay lại (cài đặt điều hướng)",
    ),
    ("Back to exit", "Quay lại để thoát"),
    ("Back in file browser", "Quay lại trong trình duyệt tệp"),
    ("Back in Reader", "Quay lại trong Reader"),
    ("Ask before exiting", "Hỏi trước khi thoát"),
    ("Exit immediately", "Thoát ngay"),
    ("Don't exit", "Không thoát"),
    ("Follow Back to exit", "Theo cài đặt Quay lại để thoát"),
    ("Go to parent folder", "Đến thư mục cha"),
    ("Go to previous location", "Đến vị trí trước"),
    ("Go to previous read page", "Đến trang đã đọc trước"),
    ("Go to file browser", "Đến trình duyệt tệp"),
];

// Fixed page-turn settings labels; stored choices and percentages stay unchanged.
const PAGE_TURN_SETTINGS_LABELS: &[(&str, &str)] = &[
    ("Default", "Mặc định"),
    ("Left / right", "Trái / phải"),
    ("Top / bottom", "Trên / dưới"),
    ("Bottom / top", "Dưới / trên"),
    ("Follow the publication", "Theo sách"),
    ("Left to right", "Trái sang phải"),
    ("Right to left", "Phải sang trái"),
    (
        "Backward and forward zone sizes",
        "Kích thước vùng lùi và tiến",
    ),
    (
        "Invert document-related dialogs",
        "Đảo hướng hộp thoại tài liệu",
    ),
    ("Mirror taps only", "Chỉ đảo hướng chạm"),
    (
        "Retained from an earlier version",
        "Được giữ lại từ phiên bản trước",
    ),
    ("With taps", "Bằng cách chạm"),
    ("With swipes", "Bằng cách vuốt"),
    ("Swipes always active", "Luôn bật vuốt"),
    (
        "Enable page swipes to change this setting",
        "Bật vuốt lật trang để thay đổi cài đặt này",
    ),
    (
        "Turn pages with horizontal swipes while touch is locked",
        "Vuốt ngang để lật trang khi cảm ứng bị khóa",
    ),
    ("Tap zones", "Vùng chạm"),
    (
        "Enable page taps to choose a layout",
        "Bật chạm lật trang để chọn bố cục",
    ),
    (
        "Invert page turn taps and swipes",
        "Đảo hướng chạm và vuốt lật trang",
    ),
    (
        "Contents, Book Map and Page Browser",
        "Mục lục, Sơ đồ sách và Duyệt trang",
    ),
    ("Defaults for new books", "Mặc định cho sách mới"),
];

// Fixed link-settings controls only; link addresses and book text stay untouched.
const LINK_SETTINGS_LABELS: &[(&str, &str)] = &[
    ("Tap to follow links", "Chạm để mở liên kết"),
    (
        "Allow larger tap area around links",
        "Mở rộng vùng chạm quanh liên kết",
    ),
    (
        "Ignore external links on tap",
        "Bỏ qua liên kết ngoài khi chạm",
    ),
    ("Swipe to go back", "Vuốt để quay lại"),
    (
        "Swipe to follow nearest link",
        "Vuốt để mở liên kết gần nhất",
    ),
    (
        "Ignore external links on swipe",
        "Bỏ qua liên kết ngoài khi vuốt",
    ),
    (
        "Swipe to jump to latest bookmark",
        "Vuốt đến dấu trang mới nhất",
    ),
    (
        "Use book font in popups",
        "Dùng phông chữ của sách trong cửa sổ nổi",
    ),
    ("Justify text in popups", "Căn đều chữ trong cửa sổ nổi"),
    (
        "Footnote popup font size",
        "Cỡ chữ chú thích trong cửa sổ nổi",
    ),
    (
        "Available when tap to follow links is on",
        "Khả dụng khi bật chạm để mở liên kết",
    ),
    (
        "Available when swipe to follow nearest link is on",
        "Khả dụng khi bật vuốt để mở liên kết gần nhất",
    ),
    (
        "Available when footnote previews are on",
        "Khả dụng khi bật xem trước chú thích",
    ),
    (
        "Available when tap or swipe to follow links is on",
        "Khả dụng khi bật chạm hoặc vuốt để mở liên kết",
    ),
    (
        "Swipe right to return to your previous location",
        "Vuốt sang phải để về vị trí trước",
    ),
    (
        "Swipe left from near a link to follow it",
        "Vuốt sang trái gần liên kết để mở",
    ),
    (
        "Swipe left when there is no link to follow",
        "Vuốt sang trái khi không có liên kết để mở",
    ),
];

// Notification-source controls only; notification messages are user-visible data.
const NOTIFICATION_SETTINGS_LABELS: &[(&str, &str)] = &[
    ("Bottom menu icons", "Biểu tượng trình đơn dưới"),
    ("Bottom menu toggles", "Công tắc trình đơn dưới"),
    ("Bottom menu ± buttons", "Nút ± trình đơn dưới"),
    (
        "Bottom menu custom values",
        "Giá trị tùy chỉnh trình đơn dưới",
    ),
    ("Bottom menu progress bars", "Thanh tiến độ trình đơn dưới"),
    ("Gestures and profiles", "Cử chỉ và hồ sơ"),
    ("Other sources", "Nguồn khác"),
    ("Show past notifications", "Hiện thông báo trước"),
    ("No notifications yet", "Chưa có thông báo"),
];

fn valid_selection_seconds(value: &str) -> bool {
    let number = value.strip_prefix(['+', '-', '−']).unwrap_or(value);
    let (whole, fraction) = number
        .split_once('.')
        .map_or((number, None), |(whole, fraction)| (whole, Some(fraction)));
    !whole.is_empty()
        && whole.bytes().all(|digit| digit.is_ascii_digit())
        && fraction.is_none_or(|digits| {
            !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit())
        })
}

fn arabic_seconds_unit(value: &str) -> &'static str {
    let unsigned = value.strip_prefix(['+', '-', '−']).unwrap_or(value);
    match unsigned.parse::<u64>() {
        Ok(2) => "ثانيتان",
        Ok(3..=10) => "ثوانٍ",
        _ => "ثانية",
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum InterfaceLanguage {
    Vietnamese,
    /// Catalan translates fixed screen headings, shared actions, reading/layout
    /// and footer controls, plus bookmark browsing; remaining controls use English.
    Catalan,
    /// Arabic enables right-to-left application chrome with a partial Reader
    /// translation catalog. Other Arabic UI strings use the English fallback.
    Arabic,
    /// Spanish translates core Reader screens and reading actions; uncovered
    /// controls keep the English fallback.
    Spanish,
    /// Japanese translates common reading controls and selected screens; the
    /// rest of the interface keeps its English fallback.
    Japanese,
    #[default]
    #[serde(other)]
    English,
}

impl InterfaceLanguage {
    pub(crate) fn wikipedia_language_code(self) -> &'static str {
        match self {
            Self::Vietnamese => "vi",
            Self::Catalan => "ca",
            Self::Arabic => "ar",
            Self::Spanish => "es",
            Self::Japanese => "ja",
            Self::English => "en",
        }
    }

    fn catalan_label(english: &str) -> Option<&'static str> {
        catalan::COMMON_LABELS
            .iter()
            .find_map(|(source, translated)| (*source == english).then_some(*translated))
    }

    fn catalan_english(label: &str) -> Option<&'static str> {
        catalan::COMMON_LABELS
            .iter()
            .find_map(|(english, translated)| (*translated == label).then_some(*english))
    }

    fn spanish_label(english: &str) -> Option<&'static str> {
        spanish::label(english)
    }

    fn spanish_english(label: &str) -> Option<&'static str> {
        spanish::english(label)
    }

    fn japanese_label(english: &str) -> Option<&'static str> {
        japanese::label(english)
    }

    fn japanese_english(label: &str) -> Option<&'static str> {
        japanese::english(label)
    }

    pub(crate) fn is_english(&self) -> bool {
        *self == Self::English
    }

    pub(crate) fn uses_english_fallback(&self) -> bool {
        *self != Self::Vietnamese
    }

    pub(crate) fn is_vietnamese(&self) -> bool {
        *self == Self::Vietnamese
    }

    pub(crate) fn is_rtl(&self) -> bool {
        matches!(self, Self::Arabic)
    }

    /// Use only with Reader-owned interface literals, never book or user text.
    pub(super) fn text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Spanish {
            return Self::spanish_label(english)
                .or_else(|| self.supplement(english))
                .unwrap_or(english);
        }
        if self == Self::Japanese {
            return Self::japanese_label(english)
                .or_else(|| self.supplement(english))
                .unwrap_or(english);
        }
        if self == Self::Catalan {
            return Self::catalan_label(english)
                .or_else(|| self.supplement(english))
                .unwrap_or(english);
        }
        if self == Self::Arabic {
            return ARABIC_TOP_CONTROL_LABELS
                .iter()
                .find_map(|(source, translated)| (*source == english).then_some(*translated))
                .or_else(|| {
                    ARABIC_COMMON_LABELS
                        .iter()
                        .find_map(|(source, translated)| {
                            (*source == english).then_some(*translated)
                        })
                })
                .or_else(|| self.supplement(english))
                .unwrap_or(english);
        }
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        if let Some(label) = vietnamese_dispatcher_label(english) {
            return label;
        }
        match english {
            "Setting name" => "Tên cài đặt",
            "Enter a setting name" => "Nhập tên cài đặt",
            "No matching settings" => "Không có cài đặt phù hợp",
            "Search languages" => "Tìm ngôn ngữ",
            "Enter a language" => "Nhập ngôn ngữ",
            "No matching languages" => "Không có ngôn ngữ phù hợp",
            "Languages" => "Ngôn ngữ",
            "Interface language" => "Ngôn ngữ giao diện",
            "Reading status" => "Trạng thái đọc",
            "Reading progress" => "Tiến độ đọc",
            "Unread" => "Chưa đọc",
            "Not started" => "Chưa bắt đầu",
            "Progress unavailable" => "Chưa có tiến độ",
            "Documents" => "Tài liệu",
            "Pages" => "Trang",
            "Controls" => "Điều khiển",
            "Exit" => "Thoát",
            "Navigation" => "Điều hướng",
            "Appearance" => "Hiển thị",
            "Settings" => "Cài đặt",
            "Reading" => "Đang đọc",
            "On hold" => "Tạm dừng",
            "Finished" => "Đã đọc xong",
            "Show bottom menu" => "Hiện trình đơn dưới",
            "Toggle status bar" => "Bật/tắt thanh trạng thái",
            "On" => "Bật",
            "Off" => "Tắt",
            "Tools" => "Công cụ",
            "Search" => "Tìm kiếm",
            "Library" => "Thư viện",
            "Contents" => "Mục lục",
            "Bookmarks" => "Dấu trang",
            "Highlights" => "Đánh dấu",
            "Find" => "Tìm",
            "Go to" => "Đến trang",
            "View" => "Xem",
            "Text" => "Văn bản",
            "Scan" => "Quét",
            // Static section names and Screen-panel controls only. Never pass
            // a document title, font name, or other user-supplied value here.
            "Type" => "Kiểu chữ",
            "Layout" => "Bố cục",
            "Margins" => "Lề",
            "Style" => "Kiểu",
            "Screen" => "Màn hình",
            "Rendering" => "Kết xuất",
            "Spacing" => "Giãn cách",
            "Page" => "Trang",
            "Screen orientation" => "Hướng màn hình",
            "Landscape" => "Ngang",
            "Keep orientation" => "Giữ hướng màn hình",
            "Interface palette" => "Giao diện sáng tối",
            "Page colors" => "Màu trang",
            "Top status header (page turns)" => "Thanh trạng thái trên (lật trang)",
            "Top status header" => "Thanh trạng thái trên",
            "Default for new books" => "Mặc định cho sách mới",
            "Follow Launcher" => "Theo Launcher",
            "Upright" => "Dọc",
            "Upside down" => "Dọc ngược",
            "Landscape left" => "Ngang trái",
            "Landscape right" => "Ngang phải",
            "Left" => "Trái",
            "Right" => "Phải",
            "Off" => "Tắt",
            "On" => "Bật",
            "Light" => "Sáng",
            "Dark" => "Tối",
            "Original" => "Gốc",
            "Inverted" => "Đảo màu",
            _ => english,
        }
    }

    /// Labels and status values used by the live Quick Display panel.
    pub(super) fn quick_display_text(self, english: &str) -> String {
        let translated = match (self, english) {
            (Self::Vietnamese, "Front light is unavailable") => "Đèn trước không khả dụng",
            (Self::Vietnamese, "Warmth is unavailable") => "Độ ấm không khả dụng",
            (Self::Vietnamese, "Could not adjust front light") => "Không thể điều chỉnh đèn trước",
            (Self::Vietnamese, "Could not adjust warmth") => "Không thể điều chỉnh độ ấm",
            (Self::Catalan, "Front light is unavailable") => "La llum frontal no està disponible",
            (Self::Catalan, "Warmth is unavailable") => "La calidesa no està disponible",
            (Self::Catalan, "Could not adjust front light") => {
                "No s'ha pogut ajustar la llum frontal"
            }
            (Self::Catalan, "Could not adjust warmth") => "No s'ha pogut ajustar la calidesa",
            (Self::Spanish, "Front light is unavailable") => "La luz frontal no está disponible",
            (Self::Spanish, "Warmth is unavailable") => "La calidez no está disponible",
            (Self::Spanish, "Could not adjust front light") => "No se pudo ajustar la luz frontal",
            (Self::Spanish, "Could not adjust warmth") => "No se pudo ajustar la calidez",
            (Self::Arabic, "Front light is unavailable") => "الإضاءة الأمامية غير متاحة",
            (Self::Arabic, "Warmth is unavailable") => "الدفء غير متاح",
            (Self::Arabic, "Could not adjust front light") => "تعذر ضبط الإضاءة الأمامية",
            (Self::Arabic, "Could not adjust warmth") => "تعذر ضبط الدفء",
            (Self::Japanese, "Front light is unavailable") => "フロントライトを利用できません",
            (Self::Japanese, "Warmth is unavailable") => "色温度を利用できません",
            (Self::Japanese, "Could not adjust front light") => "フロントライトを調整できません",
            (Self::Japanese, "Could not adjust warmth") => "色温度を調整できません",
            (Self::Spanish, "Refresh screen now") => "Actualizar la pantalla ahora",
            (Self::Spanish, "System rotation") => "Rotación del sistema",
            (Self::Spanish, "Auto rotation") => "Rotación automática",
            (Self::Spanish, "Upright") => "Vertical",
            (Self::Spanish, "Upside down") => "Boca abajo",
            (Self::Spanish, "Front light −") => "Luz frontal −",
            (Self::Spanish, "Front light +") => "Luz frontal +",
            (Self::Spanish, "Warmth −") => "Calidez −",
            (Self::Spanish, "Warmth +") => "Calidez +",
            (Self::Catalan, "System rotation") => "Rotació del sistema",
            (Self::Catalan, "Auto rotation") => "Rotació automàtica",
            (Self::Catalan, "Upright") => "Vertical",
            (Self::Catalan, "Upside down") => "Cap per avall",
            (Self::Japanese, "System rotation") => "システムの向き",
            (Self::Japanese, "Auto rotation") => "自動回転",
            (Self::Japanese, "Upright") => "縦向き",
            (Self::Japanese, "Upside down") => "上下逆",
            (Self::Arabic, "System rotation") => "دوران النظام",
            (Self::Arabic, "Auto rotation") => "التدوير التلقائي",
            (Self::Arabic, "Upright") => "عمودي",
            (Self::Arabic, "Upside down") => "مقلوب",
            (Self::Vietnamese, "System rotation") => "Hướng xoay hệ thống",
            (Self::Vietnamese, "Auto rotation") => "Tự động xoay",
            (Self::Vietnamese, "Upright") => "Dọc",
            (Self::Vietnamese, "Upside down") => "Dọc ngược",
            _ => {
                return match self {
                    Self::Japanese => self.text(english).to_owned(),
                    Self::Catalan => catalan::CATALAN_TOP_CONTROL_LABELS
                        .iter()
                        .find_map(|(source, translated)| {
                            (*source == english).then_some(*translated)
                        })
                        .or_else(|| Self::catalan_label(english))
                        .map(str::to_owned)
                        .unwrap_or_else(|| self.other_bottom_title(english)),
                    _ => self.other_bottom_title(english),
                };
            }
        };
        translated.to_owned()
    }

    /// Localize a fixed screen header. Callers must not pass book or user text.
    pub(super) fn screen_title<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Spanish {
            return Self::spanish_label(english).unwrap_or_else(|| self.text(english));
        }
        if self == Self::Japanese {
            return Self::japanese_label(english).unwrap_or_else(|| self.text(english));
        }
        if self == Self::Catalan {
            return catalan::CATALAN_SCREEN_TITLES
                .iter()
                .find_map(|(source, translated)| (*source == english).then_some(*translated))
                .unwrap_or_else(|| self.text(english));
        }
        if self == Self::Arabic {
            return self.text(english);
        }
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        SCREEN_TITLES
            .iter()
            .find_map(|(source, translated)| (*source == english).then_some(*translated))
            .unwrap_or_else(|| self.text(english))
    }

    pub(super) fn reading_progress_value(self, percent: u8) -> String {
        match self {
            Self::Vietnamese => format!("Hoàn thành {percent}%"),
            Self::Catalan => format!("{percent}% completat"),
            Self::Arabic => format!("{percent}% مكتمل"),
            Self::Spanish => format!("{percent}% completado"),
            Self::Japanese => format!("{percent}% 完了"),
            _ => format!("{percent}% complete"),
        }
    }

    /// Localize only a title from the fixed top Navigation action group.
    pub(super) fn navigation_title<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Spanish {
            return self.text(english);
        }
        if self == Self::Japanese {
            return self.text(english);
        }
        if self == Self::Catalan {
            return catalan::CATALAN_NAVIGATION_LABELS
                .iter()
                .find_map(|(key, translated)| (*key == english).then_some(*translated))
                .unwrap_or_else(|| self.text(english));
        }
        if self == Self::Arabic {
            return ARABIC_NAVIGATION_LABELS
                .iter()
                .find_map(|(key, translated)| (*key == english).then_some(*translated))
                .unwrap_or_else(|| self.text(english));
        }
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = NAVIGATION_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    /// Keep English search usable after displaying translated action titles.
    pub(super) fn navigation_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Spanish {
            return Self::spanish_english(label).unwrap_or(label);
        }
        if self == Self::Japanese {
            return Self::japanese_english(label).unwrap_or(label);
        }
        if self == Self::Catalan {
            return catalan::CATALAN_NAVIGATION_LABELS
                .iter()
                .find_map(|(english, translated)| (*translated == label).then_some(*english))
                .or_else(|| Self::catalan_english(label))
                .unwrap_or(label);
        }
        if self == Self::Arabic {
            if let Some((english, _)) = ARABIC_NAVIGATION_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        if self == Self::Vietnamese {
            if let Some((english, _)) = NAVIGATION_LABELS.iter().find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    /// These details originate in the same fixed action group, never in a book.
    pub(super) fn navigation_detail(self, english: &str) -> String {
        if self == Self::Japanese {
            return self.text(english).to_owned();
        }
        if self != Self::Vietnamese {
            return english.to_owned();
        }
        let fixed = match english {
            "Browse page thumbnails" => Some("Duyệt ảnh thu nhỏ của các trang"),
            "Preview a position, then keep it or return" => {
                Some("Xem trước vị trí, rồi giữ lại hoặc quay về")
            }
            "Choose Contents levels" => Some("Chọn cấp mục lục"),
            "On" => Some("Bật"),
            "Off" => Some("Tắt"),
            "Hidden" => Some("Đã ẩn"),
            "Shown" => Some("Đang hiện"),
            "Screen pages" => Some("Trang màn hình"),
            "Publisher labels" => Some("Số trang nhà xuất bản"),
            _ => None,
        };
        if let Some(translated) = fixed {
            return translated.to_owned();
        }
        let number_between = |prefix: &str, suffix: &str| {
            let number = english.strip_prefix(prefix)?.strip_suffix(suffix)?;
            (!number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
                .then_some(number)
        };
        if let Some(number) = number_between("Every ", " seconds") {
            return format!("Mỗi {number} giây");
        }
        if let Some(number) = number_between("", " characters per page") {
            return format!("{number} ký tự mỗi trang");
        }
        if let Some(number) = number_between("", " stable pages") {
            return format!("{number} trang cố định");
        }
        if let Some(number) = number_between("", " printed pages") {
            return format!("{number} trang in");
        }
        english.to_owned()
    }

    /// Localize only a title from the fixed top Search action group.
    pub(super) fn search_title<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Spanish {
            return self.text(english);
        }
        if self == Self::Japanese {
            return self.text(english);
        }
        if self == Self::Catalan {
            return catalan::CATALAN_SEARCH_LABELS
                .iter()
                .find_map(|(key, translated)| (*key == english).then_some(*translated))
                .unwrap_or_else(|| self.text(english));
        }
        if self == Self::Arabic {
            return ARABIC_SEARCH_LABELS
                .iter()
                .find_map(|(key, translated)| (*key == english).then_some(*translated))
                .unwrap_or_else(|| self.text(english));
        }
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = SEARCH_LABELS.iter().find(|(key, _)| *key == english) {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    /// Preserve English queries when a Search action is displayed in Vietnamese.
    pub(super) fn search_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Spanish {
            return Self::spanish_english(label).unwrap_or(label);
        }
        if self == Self::Japanese {
            return Self::japanese_english(label).unwrap_or(label);
        }
        if self == Self::Catalan {
            return catalan::CATALAN_SEARCH_LABELS
                .iter()
                .find_map(|(english, translated)| (*translated == label).then_some(*english))
                .or_else(|| Self::catalan_english(label))
                .unwrap_or(label);
        }
        if self == Self::Arabic {
            if let Some((english, _)) = ARABIC_SEARCH_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
            if let Some((english, _)) = TOP_CONTROL_LABELS
                .iter()
                .find(|(english, _)| self.text(english) == label)
            {
                return english;
            }
        }
        if self == Self::Vietnamese {
            if let Some(english) = vietnamese_dispatcher_english(label) {
                return english;
            }
            if let Some((english, _)) = SEARCH_LABELS.iter().find(|(_, value)| *value == label) {
                return english;
            }
        }
        label
    }

    /// Search group descriptions are fixed app text, never book or query content.
    pub(super) fn search_detail<'a>(self, english: &'a str) -> &'a str {
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        match english {
            "Find a reading control" => "Tìm điều khiển đọc",
            "Look up a topic" => "Tra cứu một chủ đề",
            "Display, sources and book preferences" => "Hiển thị, nguồn và tùy chọn cho sách",
            _ => english,
        }
    }

    /// Localize only a title from the fixed top Library action group.
    pub(super) fn library_title<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Spanish {
            return self.text(english);
        }
        if self == Self::Japanese {
            return self.text(english);
        }
        if self == Self::Catalan {
            return catalan::CATALAN_LIBRARY_LABELS
                .iter()
                .find_map(|(key, translated)| (*key == english).then_some(*translated))
                .unwrap_or_else(|| self.text(english));
        }
        if self == Self::Arabic {
            return self.text(english);
        }
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = LIBRARY_LABELS.iter().find(|(key, _)| *key == english) {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    /// Preserve English queries for Library actions displayed in Vietnamese.
    pub(super) fn library_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Spanish {
            return Self::spanish_english(label).unwrap_or(label);
        }
        if self == Self::Japanese {
            return Self::japanese_english(label).unwrap_or(label);
        }
        if self == Self::Catalan {
            return catalan::CATALAN_LIBRARY_LABELS
                .iter()
                .find_map(|(english, translated)| (*translated == label).then_some(*english))
                .or_else(|| Self::catalan_english(label))
                .unwrap_or(label);
        }
        if self == Self::Arabic {
            return LIBRARY_LABELS
                .iter()
                .find_map(|(english, _)| (self.text(english) == label).then_some(*english))
                .unwrap_or(label);
        }
        if self == Self::Vietnamese {
            if let Some((english, _)) = LIBRARY_LABELS.iter().find(|(_, value)| *value == label) {
                return english;
            }
        }
        label
    }

    /// Localize only an allowlisted built-in top control title.
    pub(super) fn top_control_title<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Spanish {
            return self.text(english);
        }
        if self == Self::Japanese {
            return self.text(english);
        }
        if self == Self::Catalan {
            return catalan::CATALAN_TOP_CONTROL_LABELS
                .iter()
                .find_map(|(key, translated)| (*key == english).then_some(*translated))
                .unwrap_or_else(|| self.text(english));
        }
        if self == Self::Arabic {
            return self.text(english);
        }
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) =
                TOP_CONTROL_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    /// Preserve English queries for the localized top controls.
    pub(super) fn top_control_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Spanish {
            return Self::spanish_english(label).unwrap_or(label);
        }
        if self == Self::Japanese {
            return Self::japanese_english(label).unwrap_or(label);
        }
        if self == Self::Catalan {
            return catalan::CATALAN_TOP_CONTROL_LABELS
                .iter()
                .find_map(|(english, translated)| (*translated == label).then_some(*english))
                .or_else(|| Self::catalan_english(label))
                .unwrap_or(label);
        }
        if self == Self::Arabic {
            return TOP_CONTROL_LABELS
                .iter()
                .find_map(|(english, _)| (self.text(english) == label).then_some(*english))
                .unwrap_or(label);
        }
        if self == Self::Vietnamese {
            if let Some((english, _)) = TOP_CONTROL_LABELS.iter().find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    /// Style rows only use app-owned labels and numeric fine-tune values.
    pub(super) fn text_style_title(self, english: &str) -> String {
        if self == Self::Spanish {
            if let Some(value) = english.strip_prefix("Fine tune · ") {
                return format!("Ajuste fino · {value}");
            }
            return self.text(english).to_owned();
        }
        if self == Self::Catalan {
            if let Some(value) = english.strip_prefix("Fine tune · ") {
                return format!("Ajust fi · {value}");
            }
            return catalan::CATALAN_TEXT_STYLE_LABELS
                .iter()
                .find_map(|(key, value)| (*key == english).then_some(*value))
                .unwrap_or(english)
                .to_owned();
        }
        if self == Self::Arabic {
            if let Some(value) = english.strip_prefix("Fine tune · ") {
                return format!("ضبط دقيق · {value}");
            }
            return ARABIC_TEXT_STYLE_LABELS
                .iter()
                .find_map(|(key, value)| (*key == english).then_some(*value))
                .unwrap_or(english)
                .to_owned();
        }
        if self != Self::Vietnamese {
            return english.to_owned();
        }
        if let Some(value) = english.strip_prefix("Fine tune · ") {
            return format!("Tinh chỉnh · {value}");
        }
        TEXT_STYLE_LABELS
            .iter()
            .find_map(|(key, value)| (*key == english).then_some(*value))
            .unwrap_or(english)
            .to_owned()
    }

    /// Match the untranslated name while displaying a localized Style row.
    pub(super) fn text_style_english(self, label: &str) -> String {
        if self == Self::Spanish {
            if let Some(value) = label.strip_prefix("Ajuste fino · ") {
                return format!("Fine tune · {value}");
            }
            return Self::spanish_english(label).unwrap_or(label).to_owned();
        }
        if self == Self::Catalan {
            if let Some(value) = label.strip_prefix("Ajust fi · ") {
                return format!("Fine tune · {value}");
            }
            return catalan::CATALAN_TEXT_STYLE_LABELS
                .iter()
                .find_map(|(key, value)| (*value == label).then_some(*key))
                .unwrap_or(label)
                .to_owned();
        }
        if self == Self::Arabic {
            if let Some(value) = label.strip_prefix("ضبط دقيق · ") {
                return format!("Fine tune · {value}");
            }
            return ARABIC_TEXT_STYLE_LABELS
                .iter()
                .find_map(|(key, value)| (*value == label).then_some(*key))
                .unwrap_or(label)
                .to_owned();
        }
        if self != Self::Vietnamese {
            return label.to_owned();
        }
        if let Some(value) = label.strip_prefix("Tinh chỉnh · ") {
            return format!("Fine tune · {value}");
        }
        TEXT_STYLE_LABELS
            .iter()
            .find_map(|(key, value)| (*value == label).then_some(*key))
            .unwrap_or(label)
            .to_owned()
    }

    /// Localize only fixed-document layout labels, preserving numeric values.
    pub(super) fn view_layout_title<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Spanish {
            return self.text(english);
        }
        if self == Self::Catalan {
            if let Some((_, translated)) = catalan::CATALAN_VIEW_LAYOUT_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return translated;
            }
        }
        if self == Self::Arabic {
            if let Some((_, arabic)) = ARABIC_VIEW_LAYOUT_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return arabic;
            }
        }
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) =
                VIEW_LAYOUT_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    /// Preserve English search aliases for localized layout rows.
    pub(super) fn view_layout_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Spanish {
            return Self::spanish_english(label).unwrap_or(label);
        }
        if self == Self::Catalan {
            if let Some((english, _)) = catalan::CATALAN_VIEW_LAYOUT_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        if self == Self::Arabic {
            if let Some((english, _)) = ARABIC_VIEW_LAYOUT_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        if self == Self::Vietnamese {
            if let Some((english, _)) = VIEW_LAYOUT_LABELS.iter().find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    /// Translate fixed layout labels and known numeric prefixes only.
    pub(super) fn text_layout_title(self, english: &str) -> String {
        if self == Self::Spanish {
            for (source, target) in [
                ("Side margins · ", "Márgenes laterales · "),
                ("Fine · ", "Ajuste · "),
                ("Repeated lines · ", "Líneas repetidas · "),
            ] {
                if let Some(value) = english.strip_prefix(source) {
                    return format!("{target}{value}");
                }
            }
            return self.text(english).to_owned();
        }
        if self == Self::Catalan {
            for (source, target) in [
                ("Side margins · ", "Marges laterals · "),
                ("Fine · ", "Ajust fi · "),
                ("Repeated lines · ", "Línies repetides · "),
            ] {
                if let Some(value) = english.strip_prefix(source) {
                    return format!("{target}{value}");
                }
            }
            return catalan::CATALAN_TEXT_LAYOUT_LABELS
                .iter()
                .find_map(|(key, value)| (*key == english).then_some(*value))
                .unwrap_or(english)
                .to_owned();
        }
        if self == Self::Arabic {
            for (source, target) in [
                ("Side margins · ", "هوامش جانبية · "),
                ("Fine · ", "ضبط دقيق · "),
                ("Repeated lines · ", "الأسطر المتكررة · "),
            ] {
                if let Some(value) = english.strip_prefix(source) {
                    return format!("{target}{value}");
                }
            }
            return ARABIC_TEXT_LAYOUT_LABELS
                .iter()
                .find_map(|(key, value)| (*key == english).then_some(*value))
                .unwrap_or(english)
                .to_owned();
        }
        if self != Self::Vietnamese {
            return english.to_owned();
        }
        for (source, target) in [
            ("Side margins · ", "Lề bên · "),
            ("Fine · ", "Tinh chỉnh · "),
            ("Repeated lines · ", "Dòng lặp · "),
        ] {
            if let Some(value) = english.strip_prefix(source) {
                return format!("{target}{value}");
            }
        }
        TEXT_LAYOUT_LABELS
            .iter()
            .find_map(|(key, value)| (*key == english).then_some(*value))
            .unwrap_or(english)
            .to_owned()
    }

    /// Preserve English search aliases for layout rows, including numeric values.
    pub(super) fn text_layout_english(self, label: &str) -> String {
        if self == Self::Spanish {
            for (target, source) in [
                ("Márgenes laterales · ", "Side margins · "),
                ("Ajuste · ", "Fine · "),
                ("Líneas repetidas · ", "Repeated lines · "),
            ] {
                if let Some(value) = label.strip_prefix(target) {
                    return format!("{source}{value}");
                }
            }
            return Self::spanish_english(label).unwrap_or(label).to_owned();
        }
        if self == Self::Catalan {
            for (source, target) in [
                ("Marges laterals · ", "Side margins · "),
                ("Ajust fi · ", "Fine · "),
                ("Línies repetides · ", "Repeated lines · "),
            ] {
                if let Some(value) = label.strip_prefix(source) {
                    return format!("{target}{value}");
                }
            }
            return catalan::CATALAN_TEXT_LAYOUT_LABELS
                .iter()
                .find_map(|(key, value)| (*value == label).then_some(*key))
                .unwrap_or(label)
                .to_owned();
        }
        if self == Self::Arabic {
            for (source, target) in [
                ("هوامش جانبية · ", "Side margins · "),
                ("ضبط دقيق · ", "Fine · "),
                ("الأسطر المتكررة · ", "Repeated lines · "),
            ] {
                if let Some(value) = label.strip_prefix(source) {
                    return format!("{target}{value}");
                }
            }
            return ARABIC_TEXT_LAYOUT_LABELS
                .iter()
                .find_map(|(key, value)| (*value == label).then_some(*key))
                .unwrap_or(label)
                .to_owned();
        }
        if self != Self::Vietnamese {
            return label.to_owned();
        }
        for (source, target) in [
            ("Lề bên · ", "Side margins · "),
            ("Tinh chỉnh · ", "Fine · "),
            ("Dòng lặp · ", "Repeated lines · "),
        ] {
            if let Some(value) = label.strip_prefix(source) {
                return format!("{target}{value}");
            }
        }
        TEXT_LAYOUT_LABELS
            .iter()
            .find_map(|(key, value)| (*value == label).then_some(*key))
            .unwrap_or(label)
            .to_owned()
    }

    /// Translate labels on the six audited panels, retaining numeric suffixes.
    pub(super) fn other_bottom_title(self, english: &str) -> String {
        if self == Self::Spanish {
            return self.text(english).to_owned();
        }
        if self == Self::Catalan {
            for &(source, target) in catalan::CATALAN_OTHER_BOTTOM_PREFIXES {
                if let Some(value) = english.strip_prefix(source) {
                    return format!("{target}{value}");
                }
            }
            return catalan::CATALAN_OTHER_BOTTOM_LABELS
                .iter()
                .find_map(|(key, value)| (*key == english).then_some(*value))
                .unwrap_or(english)
                .to_owned();
        }
        if self == Self::Arabic {
            for &(source, target) in ARABIC_OTHER_BOTTOM_PREFIXES {
                if let Some(value) = english.strip_prefix(source) {
                    return format!("{target}{value}");
                }
            }
            return ARABIC_OTHER_BOTTOM_LABELS
                .iter()
                .find_map(|(key, value)| (*key == english).then_some(*value))
                .unwrap_or(english)
                .to_owned();
        }
        if self != Self::Vietnamese {
            return english.to_owned();
        }
        for &(source, target) in OTHER_BOTTOM_PREFIXES {
            if let Some(value) = english.strip_prefix(source) {
                return format!("{target}{value}");
            }
        }
        OTHER_BOTTOM_LABELS
            .iter()
            .find_map(|(key, value)| (*key == english).then_some(*value))
            .unwrap_or(english)
            .to_owned()
    }

    /// Return the English alias for a localized audited-panel row.
    pub(super) fn other_bottom_english(self, label: &str) -> String {
        if self == Self::Spanish {
            return Self::spanish_english(label).unwrap_or(label).to_owned();
        }
        if self == Self::Catalan {
            for &(source, target) in catalan::CATALAN_OTHER_BOTTOM_PREFIXES {
                if let Some(value) = label.strip_prefix(target) {
                    return format!("{source}{value}");
                }
            }
            return catalan::CATALAN_OTHER_BOTTOM_LABELS
                .iter()
                .find_map(|(key, value)| (*value == label).then_some(*key))
                .unwrap_or(label)
                .to_owned();
        }
        if self == Self::Arabic {
            for &(source, target) in ARABIC_OTHER_BOTTOM_PREFIXES {
                if let Some(value) = label.strip_prefix(target) {
                    return format!("{source}{value}");
                }
            }
            return ARABIC_OTHER_BOTTOM_LABELS
                .iter()
                .find_map(|(key, value)| (*value == label).then_some(*key))
                .unwrap_or(label)
                .to_owned();
        }
        if self != Self::Vietnamese {
            return label.to_owned();
        }
        for &(target, source) in OTHER_BOTTOM_PREFIXES {
            if let Some(value) = label.strip_prefix(source) {
                return format!("{target}{value}");
            }
        }
        OTHER_BOTTOM_LABELS
            .iter()
            .find_map(|(key, value)| (*value == label).then_some(*key))
            .unwrap_or(label)
            .to_owned()
    }

    /// Translate an app-owned Pages grid action title.
    pub(super) fn page_action_title<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Spanish {
            return self.text(english);
        }
        if self == Self::Japanese {
            return self.text(english);
        }
        if self == Self::Catalan {
            return catalan::CATALAN_PAGE_ACTION_LABELS
                .iter()
                .find_map(|(key, translated)| (*key == english).then_some(*translated))
                .unwrap_or_else(|| self.text(english));
        }
        if self == Self::Arabic {
            return ARABIC_PAGE_ACTION_LABELS
                .iter()
                .find_map(|(key, translated)| (*key == english).then_some(*translated))
                .unwrap_or_else(|| self.text(english));
        }
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) =
                PAGE_ACTION_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    /// Preserve English menu searches for translated Pages actions.
    pub(super) fn page_action_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Spanish {
            return Self::spanish_english(label).unwrap_or(label);
        }
        if self == Self::Japanese {
            return Self::japanese_english(label).unwrap_or(label);
        }
        if self == Self::Catalan {
            return catalan::CATALAN_PAGE_ACTION_LABELS
                .iter()
                .find_map(|(english, translated)| (*translated == label).then_some(*english))
                .or_else(|| Self::catalan_english(label))
                .unwrap_or(label);
        }
        if self == Self::Arabic {
            return ARABIC_PAGE_ACTION_LABELS
                .iter()
                .find_map(|(english, translated)| (*translated == label).then_some(*english))
                .or_else(|| {
                    PAGE_ACTION_LABELS
                        .iter()
                        .find_map(|(english, _)| (self.text(english) == label).then_some(*english))
                })
                .unwrap_or(label);
        }
        if self == Self::Vietnamese {
            if let Some((english, _)) = PAGE_ACTION_LABELS.iter().find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    /// Fixed selected-text popup labels only; never pass selected or user text.
    pub(super) fn selection_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Spanish {
            return self.text(english);
        }
        if self == Self::Japanese {
            return self.text(english);
        }
        if self == Self::Catalan {
            return self.text(english);
        }
        if self == Self::Arabic {
            return self.text(english);
        }
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        match english {
            "Select" => "Chọn",
            "Highlight" => "Tô sáng",
            "Copy" => "Sao chép",
            "Note" => "Ghi chú",
            "Add note" => "Thêm ghi chú",
            "Dictionary" => "Từ điển",
            "Wikipedia" => "Wikipedia",
            "Translate" => "Dịch",
            "Follow link" => "Mở liên kết",
            "Find" => "Tìm",
            "Search" => "Tìm",
            "Chapter" => "Chương",
            "View HTML" => "Xem HTML",
            "Hyphenate" => "Ngắt từ",
            "Cancel" => "Hủy",
            "Done" => "Xong",
            "Highlight · choose style" => "Tô sáng · chọn kiểu",
            "Highlight · choose color" => "Tô sáng · chọn màu",
            "Lighten" => "Làm sáng",
            "Underline" => "Gạch dưới",
            "Strikethrough" => "Gạch ngang",
            "Invert" => "Đảo màu",
            "Red" => "Đỏ",
            "Orange" => "Cam",
            "Yellow" => "Vàng",
            "Green" => "Xanh lá",
            "Olive" => "Ô liu",
            "Cyan" => "Xanh lơ",
            "Blue" => "Xanh dương",
            "Purple" => "Tím",
            "Gray" => "Xám",
            "Tap a word to extend · Highlight to save · Copy text" => {
                "Chạm từ để mở rộng · Tô sáng để lưu · Sao chép"
            }
            "Tap another word to extend" => "Chạm từ khác để mở rộng",
            _ => english,
        }
    }

    /// Translate only fixed end-of-document UI labels and status text.
    pub(super) fn reading_font_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Catalan {
            if let Some((_, translated)) = catalan::CATALAN_READING_FONT_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return translated;
            }
        }
        if self == Self::Arabic {
            if let Some((_, arabic)) = ARABIC_READING_FONT_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return arabic;
            }
        }
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) =
                READING_FONT_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn footer_settings_status<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Catalan {
            if let Some((_, translated)) = catalan::CATALAN_FOOTER_SETTINGS_STATUSES
                .iter()
                .find(|(key, _)| *key == english)
            {
                return translated;
            }
        }
        if self == Self::Arabic {
            if let Some((_, arabic)) = ARABIC_FOOTER_SETTINGS_STATUSES
                .iter()
                .find(|(key, _)| *key == english)
            {
                return arabic;
            }
        }
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = FOOTER_SETTINGS_STATUSES
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    /// Localize the selected footer mode shown as a value in Quick Display.
    pub(super) fn status_bar_mode_text<'a>(self, english: &'a str) -> &'a str {
        match self {
            Self::Catalan => catalan::CATALAN_FOOTER_SETTINGS_STATUSES
                .iter()
                .find_map(|(key, value)| (*key == english).then_some(*value))
                .unwrap_or(english),
            Self::Arabic => ARABIC_FOOTER_SETTINGS_STATUSES
                .iter()
                .find_map(|(key, value)| (*key == english).then_some(*value))
                .unwrap_or(english),
            Self::Vietnamese => FOOTER_SETTINGS_STATUSES
                .iter()
                .find_map(|(key, value)| (*key == english).then_some(*value))
                .unwrap_or(english),
            Self::Spanish | Self::Japanese => self.text(english),
            Self::English => english,
        }
    }

    pub(super) fn footer_settings_title<'a>(self, english: &'a str) -> &'a str {
        if matches!(self, Self::Spanish | Self::Japanese) {
            return self.text(english);
        }
        if self == Self::Catalan {
            if let Some((_, translated)) = catalan::CATALAN_FOOTER_SETTINGS_TITLES
                .iter()
                .find(|(key, _)| *key == english)
            {
                return translated;
            }
        }
        if self == Self::Arabic {
            if let Some((_, arabic)) = ARABIC_FOOTER_SETTINGS_TITLES
                .iter()
                .find(|(key, _)| *key == english)
            {
                return arabic;
            }
        }
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = FOOTER_SETTINGS_TITLES
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn footer_settings_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Spanish {
            return Self::spanish_english(label).unwrap_or(label);
        }
        if self == Self::Japanese {
            return Self::japanese_english(label).unwrap_or(label);
        }
        if self == Self::Catalan {
            if let Some((english, _)) = catalan::CATALAN_FOOTER_SETTINGS_TITLES
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        if self == Self::Arabic {
            if let Some((english, _)) = ARABIC_FOOTER_SETTINGS_TITLES
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        if self == Self::Vietnamese {
            if let Some((english, _)) = FOOTER_SETTINGS_TITLES
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    pub(super) fn status_bar_settings_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Catalan {
            if let Some((_, translated)) = catalan::CATALAN_STATUS_BAR_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return translated;
            }
        }
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = STATUS_BAR_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn status_bar_settings_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Catalan {
            if let Some((english, _)) = catalan::CATALAN_STATUS_BAR_SETTINGS_LABELS
                .iter()
                .find(|(_, translated)| *translated == label)
            {
                return english;
            }
        }
        if self == Self::Vietnamese {
            if let Some((english, _)) = STATUS_BAR_SETTINGS_LABELS
                .iter()
                .find(|(_, translated)| *translated == label)
            {
                return english;
            }
        }
        label
    }

    pub(super) fn auto_turn_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Catalan {
            if let Some((_, translated)) = catalan::CATALAN_AUTO_TURN_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return translated;
            }
        }
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = AUTO_TURN_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn auto_turn_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Catalan {
            if let Some((english, _)) = catalan::CATALAN_AUTO_TURN_LABELS
                .iter()
                .find(|(_, translated)| *translated == label)
            {
                return english;
            }
        }
        if self == Self::Vietnamese {
            if let Some((english, _)) = AUTO_TURN_LABELS
                .iter()
                .find(|(_, translated)| *translated == label)
            {
                return english;
            }
        }
        label
    }

    pub(super) fn selection_settings_text(self, value: &str) -> String {
        if self == Self::Arabic {
            if let Some(number) = value.strip_suffix(" seconds")
                && valid_selection_seconds(number)
            {
                return format!("{number} {}", arabic_seconds_unit(number));
            }
            if let Some((_, arabic)) = ARABIC_SELECTION_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == value)
            {
                return (*arabic).to_owned();
            }
        }
        if self == Self::Catalan {
            if let Some(number) = value.strip_suffix(" seconds") {
                if valid_selection_seconds(number) {
                    return format!("{number} segons");
                }
            }
            if let Some((_, translated)) = catalan::CATALAN_SELECTION_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == value)
            {
                return (*translated).to_owned();
            }
        }
        if self == Self::Vietnamese {
            if let Some(number) = value.strip_suffix(" seconds") {
                if valid_selection_seconds(number) {
                    return format!("{number} giây");
                }
            }
            if let Some((_, vietnamese)) = SELECTION_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == value)
            {
                return (*vietnamese).to_owned();
            }
        }
        self.supplement(value).unwrap_or(value).to_owned()
    }

    pub(super) fn selection_settings_english(self, value: &str) -> String {
        if self == Self::Arabic {
            for unit in [" ثانية", " ثانيتان", " ثوانٍ"] {
                if let Some(number) = value.strip_suffix(unit)
                    && valid_selection_seconds(number)
                {
                    return format!("{number} seconds");
                }
            }
            if let Some((english, _)) = ARABIC_SELECTION_SETTINGS_LABELS
                .iter()
                .find(|(_, translated)| *translated == value)
            {
                return (*english).to_owned();
            }
        }
        if self == Self::Catalan {
            if let Some(number) = value.strip_suffix(" segons") {
                if valid_selection_seconds(number) {
                    return format!("{number} seconds");
                }
            }
            if let Some((english, _)) = catalan::CATALAN_SELECTION_SETTINGS_LABELS
                .iter()
                .find(|(_, translated)| *translated == value)
            {
                return (*english).to_owned();
            }
        }
        if self == Self::Vietnamese {
            if let Some(number) = value.strip_suffix(" giây") {
                if valid_selection_seconds(number) {
                    return format!("{number} seconds");
                }
            }
            if let Some((english, _)) = SELECTION_SETTINGS_LABELS
                .iter()
                .find(|(_, translated)| *translated == value)
            {
                return (*english).to_owned();
            }
        }
        value.to_owned()
    }

    pub(super) fn overview_page_action_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = OVERVIEW_PAGE_ACTION_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn bookmark_list_settings_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Catalan {
            return catalan::CATALAN_BOOKMARK_LIST_SETTINGS_LABELS
                .iter()
                .find_map(|(key, translated)| (*key == english).then_some(*translated))
                .unwrap_or_else(|| self.text(english));
        }
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = BOOKMARK_LIST_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn bookmark_list_settings_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Catalan {
            return catalan::CATALAN_BOOKMARK_LIST_SETTINGS_LABELS
                .iter()
                .find_map(|(english, translated)| (*translated == label).then_some(*english))
                .or_else(|| Self::catalan_english(label))
                .unwrap_or(label);
        }
        if self == Self::Vietnamese {
            if let Some((english, _)) = BOOKMARK_LIST_SETTINGS_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    pub(super) fn bookmark_list_settings_detail(self, detail: &str) -> String {
        if self == Self::Catalan {
            if let Some(number) = detail
                .strip_prefix("Automatic (")
                .and_then(|s| s.strip_suffix(')'))
            {
                if !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit()) {
                    return format!("Automàtic ({number})");
                }
            }
        }
        if self == Self::Vietnamese {
            if let Some(number) = detail
                .strip_prefix("Automatic (")
                .and_then(|s| s.strip_suffix(')'))
            {
                if !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit()) {
                    return format!("Tự động ({number})");
                }
            }
        }
        self.bookmark_list_settings_text(detail).to_owned()
    }

    pub(super) fn end_document_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) =
                END_DOCUMENT_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    /// Preserve English searches for end-of-document preference rows.
    pub(super) fn end_document_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((english, _)) = END_DOCUMENT_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    /// Fixed dictionary popup chrome only; never pass headwords, source names,
    /// definitions, lookup results, or dynamic notices through this function.
    pub(super) fn dictionary_popup_text<'a>(self, english: &'a str) -> &'a str {
        if self != Self::Vietnamese {
            return self.text(english);
        }
        match english {
            "Forgot" => "Đã quên",
            "Got it" => "Đã nhớ",
            "Dictionary" => "Từ điển",
            "Save word" => "Lưu từ",
            "Remove word" => "Xóa từ",
            "Find" => "Tìm",
            "End find" => "Kết thúc tìm",
            "Wikipedia" => "Wikipedia",
            "Search book" => "Tìm trong sách",
            "Highlight" => "Tô sáng",
            "Unhighlight" => "Bỏ tô sáng",
            "Previous" => "Trước",
            "Next" => "Tiếp",
            "Expand" => "Mở rộng",
            "Collapse" => "Thu gọn",
            "Translate" => "Dịch",
            "Close" => "Đóng",
            "Cancel" => "Hủy",
            "Back" => "Quay lại",
            "Done" => "Xong",
            "Results" => "Kết quả",
            "Look up" => "Tra cứu",
            "Search with preset" => "Tìm bằng bộ cài sẵn",
            "Previous actions" => "Tùy chọn trước",
            "Next actions" => "Tùy chọn tiếp",
            "Sources" => "Nguồn",
            "All Results" => "Mọi kết quả",
            "Dictionary Results" => "Kết quả từ điển",
            "Dictionary Sources" => "Nguồn từ điển",
            "Headword only" => "Chỉ có từ mục",
            "Searching for similar words" => "Đang tìm từ tương tự",
            "No matches from this preset" => "Không có kết quả từ bộ này",
            "No dictionaries enabled for this book" => "Chưa bật từ điển cho sách này",
            "No matches in installed dictionaries" => "Không tìm thấy trong từ điển đã cài",
            "No results found" => "Không tìm thấy kết quả",
            "Word or phrase" => "Từ hoặc cụm từ",
            "Try similar spellings for this lookup" => "Thử cách viết tương tự",
            "Fuzzy search" => "Tìm gần đúng",
            "Edit lookup word" => "Sửa từ tra cứu",
            "Find in definition" => "Tìm trong định nghĩa",
            _ => english,
        }
    }

    /// Format a generated dictionary source count without changing its value.
    pub(super) fn dictionary_results_count(self, count: usize) -> String {
        if self == Self::Vietnamese {
            format!("{count} kết quả")
        } else {
            format!("{count} results")
        }
    }

    /// Fixed online lookup controls only; never pass article, query or provider text.
    pub(super) fn online_popup_text<'a>(self, english: &'a str) -> &'a str {
        if self != Self::Vietnamese {
            return self.text(english);
        }
        match english {
            "Cancel" => "Hủy",
            "Back" => "Quay lại",
            "Done" => "Xong",
            "Previous" => "Trước",
            "Next" => "Tiếp",
            "Next result" => "Kết quả tiếp",
            "Full article" => "Toàn bài",
            "Open image" => "Mở hình",
            "Edit topic" => "Sửa chủ đề",
            "From" => "Từ",
            "Languages" => "Ngôn ngữ",
            "Language" => "Ngôn ngữ",
            "Editions" => "Phiên bản",
            "Wikipedia editions" => "Các phiên bản Wikipedia",
            "Other editions" => "Phiên bản khác",
            "Article versions" => "Các bản ngôn ngữ",
            "Looking up the text…" => "Đang tra cứu…",
            "Search" => "Tìm",
            "Translate" => "Dịch",
            "Wikipedia topic" => "Chủ đề Wikipedia",
            "Source language" => "Ngôn ngữ nguồn",
            "Lookup language" => "Ngôn ngữ tra cứu",
            "Apply" => "Áp dụng",
            "Enter a word or a short phrase." => "Nhập một từ hoặc cụm từ ngắn.",
            "Enter auto to detect the language, or a language code such as en, vi, fr or zh-CN." => {
                "Nhập auto để nhận diện ngôn ngữ, hoặc mã như en, vi, fr hay zh-CN."
            }
            "Enter a language code such as en, vi, fr or zh-CN." => {
                "Nhập mã ngôn ngữ như en, vi, fr hay zh-CN."
            }
            _ => english,
        }
    }

    /// Describe where the pending lookup sends data without changing its target.
    pub(super) fn online_disclosure(self, wikipedia: bool, target: &str) -> String {
        match (self, wikipedia) {
            (Self::Vietnamese, true) => {
                format!("Tìm kiếm gửi chủ đề này đến {target}.wikipedia.org.")
            }
            (Self::Vietnamese, false) => {
                format!("Dịch gửi văn bản này đến {target}. Mở Ngôn ngữ để thay đổi ngôn ngữ dịch.")
            }
            (_, true) => format!("Search sends this topic to {target}.wikipedia.org."),
            (_, false) => format!(
                "Translate sends this text to {target}. Open Language to change the translation language."
            ),
        }
    }

    /// Reader-owned Contents navigation labels, never chapter or query text.
    pub(super) fn contents_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Japanese {
            return self.text(english);
        }
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        match english {
            "Contents" => "Mục lục",
            "Alternative contents" => "Mục lục thay thế",
            "Search contents" => "Tìm mục lục",
            "Heading text, or * to show all" => "Nhập tiêu đề, hoặc * để hiện tất cả",
            "Find" => "Tìm",
            "Back" => "Quay lại",
            "No matching headings" => "Không tìm thấy tiêu đề phù hợp",
            "Add current location" => "Thêm vị trí hiện tại",
            "Add from bookmark" => "Thêm từ dấu trang",
            "Edit chapters" => "Sửa các chương",
            "Use publisher contents" => "Dùng mục lục nhà xuất bản",
            "Use custom contents" => "Dùng mục lục tùy chỉnh",
            "Page browser" => "Duyệt trang",
            "Hold a page to add or edit a chapter" => "Nhấn giữ trang để thêm hoặc sửa chương",
            "Edit chapter" => "Sửa chương",
            "Add chapter" => "Thêm chương",
            "Chapter title" => "Tên chương",
            "Save" => "Lưu",
            "Cancel" => "Hủy",
            "Remove chapter" => "Xóa chương",
            "Starts on page" => "Bắt đầu ở trang",
            "Remove this chapter?" => "Xóa chương này?",
            "You can add this location again from Contents." => {
                "Bạn có thể thêm lại vị trí này từ Mục lục."
            }
            "Remove" => "Xóa",
            "Use document headings?" => "Dùng tiêu đề tài liệu?",
            "Restore publisher contents?" => "Khôi phục mục lục nhà xuất bản?",
            "Build the table of contents from this book's headings." => {
                "Tạo mục lục từ các tiêu đề trong sách này."
            }
            "Switch back to the table of contents supplied with this book." => {
                "Chuyển lại mục lục được cung cấp cùng sách này."
            }
            "Use headings" => "Dùng tiêu đề",
            "Restore" => "Khôi phục",
            "Building the outline" => "Đang tạo dàn mục",
            "No readable chapters found" => "Không tìm thấy chương có thể đọc",
            "Building contents…" => "Đang tạo mục lục…",
            "Showing publisher contents" => "Đang hiện mục lục nhà xuất bản",
            "The alternative contents could not be built" => "Không thể tạo mục lục thay thế",
            "Generated outline" => "Mục lục tự tạo",
            "Build from headings in the book" => "Tạo từ các tiêu đề trong sách",
            "Manage custom contents" => "Quản lý mục lục tùy chỉnh",
            "Custom contents" => "Mục lục tùy chỉnh",
            "Current section" => "Mục hiện tại",
            "Page" => "Trang",
            "Chapter" => "Chương",
            "Previous" => "Trước",
            "Next" => "Tiếp",
            "Search" => "Tìm kiếm",
            "Clear" => "Xóa",
            "Query:" => "Từ tìm:",
            _ => english,
        }
    }

    /// Fixed bookmark-browser controls and mark-kind labels only.
    pub(super) fn bookmark_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Japanese {
            return self.text(english);
        }
        if self == Self::Catalan {
            return catalan::CATALAN_BOOKMARK_BROWSER_LABELS
                .iter()
                .find_map(|(key, translated)| (*key == english).then_some(*translated))
                .or_else(|| {
                    catalan::CATALAN_BOOKMARK_LIST_SETTINGS_LABELS
                        .iter()
                        .find_map(|(key, translated)| (*key == english).then_some(*translated))
                })
                .unwrap_or_else(|| self.text(english));
        }
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        match english {
            "Bookmark sources" => "Nguồn dấu trang",
            "Bookmark browser" => "Duyệt dấu trang",
            "Bookmark filters" => "Bộ lọc dấu trang",
            "Remove notes" => "Xóa ghi chú",
            "Remove marks" => "Xóa dấu",
            "Choose marks" => "Chọn dấu",
            "No marks selected" => "Chưa chọn dấu nào",
            "Remove matching marks (this book)" => "Xóa dấu phù hợp (sách này)",
            "Selected marks and their notes will be deleted" => {
                "Dấu đã chọn và ghi chú của chúng sẽ bị xóa"
            }
            "Delete marks" => "Xóa dấu",
            "Marks removed" => "Đã xóa dấu",
            "Edit note" => "Sửa ghi chú",
            "Edit" => "Sửa",
            "Remove" => "Xóa",
            "Remove mark" => "Xóa dấu",
            "Remove this mark?" => "Xóa dấu này?",
            "This mark and its note will be deleted." => "Dấu này và ghi chú của nó sẽ bị xóa.",
            "Remove note" => "Xóa ghi chú",
            "Save note" => "Lưu ghi chú",
            "Insert quote" => "Chèn trích dẫn",
            "Copy quote" => "Chép đoạn",
            "Copy text" => "Chép chữ",
            "Copy note" => "Chép ghi chú",
            "Text copied" => "Đã chép chữ",
            "Note copied" => "Đã chép ghi chú",
            "Quote" => "Trích dẫn",
            "Paste" => "Dán",
            "Save" => "Lưu",
            "New line" => "Dòng mới",
            "Keep editing" => "Tiếp tục sửa",
            "Note saved" => "Đã lưu ghi chú",
            "Remove this note? The saved mark will remain." => {
                "Xóa ghi chú này? Dấu đã lưu vẫn được giữ."
            }
            "Page" => "Trang",
            "Chapter" => "Chương",
            "Choose notes" => "Chọn ghi chú",
            "Clear selection" => "Bỏ chọn tất cả",
            "Not selected" => "Chưa chọn",
            "No notes selected" => "Chưa chọn ghi chú nào",
            "Select all" => "Chọn tất cả",
            "Select page" => "Chọn trang này",
            "Done" => "Xong",
            "Remove matching notes (this book)" => "Xóa ghi chú phù hợp (sách này)",
            "Bookmarks and highlights will remain" => "Dấu trang và đoạn tô sáng vẫn được giữ",
            "Delete notes" => "Xóa ghi chú",
            "Notes removed" => "Đã xóa ghi chú",
            "Cancel" => "Hủy",
            "Highlight color filter" => "Lọc màu tô sáng",
            "Find saved marks" => "Tìm dấu đã lưu",
            "Saved mark" => "Dấu đã lưu",
            "Choose books" => "Chọn sách",
            "Choose collections" => "Chọn bộ sưu tập",
            "Book information" => "Thông tin sách",
            "Choose an author" => "Chọn tác giả",
            "Choose a series" => "Chọn bộ sách",
            "Choose a language" => "Chọn ngôn ngữ",
            "Choose a keyword" => "Chọn từ khóa",
            "Book description" => "Mô tả sách",
            "Sources" => "Nguồn",
            "Filters" => "Bộ lọc",
            "History" => "Lịch sử",
            "Current book" => "Sách đang đọc",
            "Current folder" => "Thư mục hiện tại",
            "Show current page in results" => "Hiện trang đang đọc trong kết quả",
            "Latest saved mark" => "Dấu đã lưu mới nhất",
            "No matching marks in the current book" => "Không có dấu phù hợp trong sách đang đọc",
            "No matching marks" => "Không có dấu phù hợp",
            "No matching marks in the current chapter" => {
                "Không có dấu phù hợp trong chương đang đọc"
            }
            "Collections" => "Bộ sưu tập",
            "Selected books" => "Sách đã chọn",
            "Archived books" => "Sách đã lưu trữ",
            "Documents" => "Tài liệu",
            "Documents and subfolders" => "Tài liệu và thư mục con",
            "Choose a folder" => "Chọn thư mục",
            "Choose a folder with subfolders" => "Chọn thư mục và thư mục con",
            "Hold a source to make it the default" => "Nhấn giữ nguồn để đặt mặc định",
            "Default source" => "Nguồn mặc định",
            "Clear default source" => "Xóa nguồn mặc định",
            "Book" => "Sách",
            "Archived · Source file unavailable" => "Đã lưu trữ · Không có tệp nguồn",
            "Open book" => "Mở sách",
            "View cover" => "Xem bìa",
            "Read description" => "Đọc mô tả",
            "Source file" => "Tệp nguồn",
            "Book metadata" => "Siêu dữ liệu sách",
            "Reading metadata" => "Đang đọc siêu dữ liệu",
            "Not available" => "Không có sẵn",
            "Language" => "Ngôn ngữ",
            "Unknown language" => "Ngôn ngữ không rõ",
            "Series" => "Bộ sách",
            "Unknown series" => "Bộ sách không rõ",
            "Keywords" => "Từ khóa",
            "Keyword" => "Từ khóa",
            "Not supplied" => "Chưa cung cấp",
            "Description" => "Mô tả",
            "Apply book selection" => "Áp dụng sách đã chọn",
            "Select or clear all" => "Chọn hoặc bỏ chọn tất cả",
            "Select by author" => "Chọn theo tác giả",
            "Select by series" => "Chọn theo bộ sách",
            "Select by language" => "Chọn theo ngôn ngữ",
            "Select by keyword" => "Chọn theo từ khóa",
            "Unknown author" => "Tác giả không rõ",
            "Apply collections" => "Áp dụng bộ sưu tập",
            "Use this folder and subfolders" => "Dùng thư mục này và thư mục con",
            "Use this folder" => "Dùng thư mục này",
            "Up" => "Lên",
            "Clear filters" => "Xóa bộ lọc",
            "Highlight color" => "Màu tô sáng",
            "All colors" => "Mọi màu",
            "Choose one or more colors to export. Color and style filters are combined." => {
                "Chọn một hoặc nhiều màu để xuất. Bộ lọc màu và kiểu được kết hợp."
            }
            "Show saved highlights and notes with this color. Page bookmarks have no highlight color." => {
                "Hiện đoạn tô sáng và ghi chú có màu này. Dấu trang không có màu tô sáng."
            }
            "Reading book metadata" => "Đang đọc siêu dữ liệu sách",
            "No keywords" => "Không có từ khóa",
            "Books with matches" => "Sách có kết quả",
            "Filter by book" => "Lọc theo sách",
            "Sort direction" => "Thứ tự sắp xếp",
            "Reverse" => "Đảo ngược",
            "Forward" => "Xuôi",
            "Reading order" => "Thứ tự đọc",
            "Date added" => "Ngày thêm",
            "All types" => "Mọi loại",
            "All styles" => "Mọi kiểu",
            "Selected" => "Đã chọn",
            "Lighten" => "Làm sáng",
            "Underline" => "Gạch dưới",
            "Strikethrough" => "Gạch ngang",
            "Invert" => "Đảo màu",
            "Red" => "Đỏ",
            "Orange" => "Cam",
            "Yellow" => "Vàng",
            "Green" => "Xanh lá",
            "Olive" => "Ô liu",
            "Cyan" => "Xanh lơ",
            "Blue" => "Xanh dương",
            "Purple" => "Tím",
            "Gray" => "Xám",
            "Find" => "Tìm",
            "Find bookmarks" => "Tìm dấu trang",
            "Filter edited highlights" => "Lọc đoạn tô sáng đã sửa",
            "Show all saved marks" => "Hiện mọi dấu đã lưu",
            "Bookmark search results" => "Kết quả tìm dấu trang",
            "Bookmark, highlighted text, or note" => "Dấu trang, đoạn tô sáng hoặc ghi chú",
            "Case sensitive" => "Phân biệt hoa thường",
            "Bookmarks" => "Dấu trang",
            "Highlights" => "Đoạn tô sáng",
            "Notes" => "Ghi chú",
            "Back" => "Quay lại",
            "Bookmark, highlighted text or note" => "Dấu trang, đoạn tô sáng hoặc ghi chú",
            "Match case" => "Phân biệt hoa thường",
            "Case" => "Hoa/thường",
            "Search options" => "Tùy chọn tìm kiếm",
            "Types filtered" => "Đang lọc loại dấu",
            "Bookmark" => "Dấu trang",
            "Bookmark note" => "Ghi chú dấu trang",
            "Page bookmark" => "Dấu trang",
            "Highlight" => "Đoạn tô sáng",
            "Note" => "Ghi chú",
            "First" => "Đầu",
            "Previous mark" => "Dấu trước",
            "Last" => "Cuối",
            "Next mark" => "Dấu tiếp",
            "View in book" => "Xem trong sách",
            "Archived mark" => "Dấu đã lưu trữ",
            "Previous text" => "Đoạn trước",
            "Next text" => "Đoạn tiếp",
            _ => english,
        }
    }

    pub(super) fn bookmark_counts(self, marks: usize, books: usize) -> String {
        if self == Self::Catalan {
            let mark = if marks == 1 { "marca" } else { "marques" };
            let book = if books == 1 { "llibre" } else { "llibres" };
            return format!("{marks} {mark} en {books} {book}");
        }
        if self == Self::Vietnamese {
            format!("{marks} dấu trong {books} sách")
        } else {
            let mark = if marks == 1 { "mark" } else { "marks" };
            let book = if books == 1 { "book" } else { "books" };
            format!("{marks} {mark} in {books} {book}")
        }
    }

    pub(super) fn bookmark_books_count(self, count: usize) -> String {
        if self == Self::Catalan {
            return format!("{count} {}", if count == 1 { "llibre" } else { "llibres" });
        }
        if self == Self::Vietnamese {
            format!("{count} sách")
        } else {
            format!("{count} {}", if count == 1 { "book" } else { "books" })
        }
    }

    pub(super) fn bookmark_books_remaining(self, count: usize) -> String {
        if self == Self::Catalan {
            return format!("{count} llibres restants");
        }
        if self == Self::Vietnamese {
            format!("Còn {count} sách")
        } else {
            format!("{count} books remaining")
        }
    }

    pub(super) fn bookmark_selected_count(self, count: usize) -> String {
        if self == Self::Catalan {
            return format!("{count} elements seleccionats");
        }
        if self == Self::Vietnamese {
            format!("Đã chọn {count}")
        } else {
            format!("{count} selected")
        }
    }

    pub(super) fn bookmark_mark_count(self, count: usize) -> String {
        if self == Self::Catalan {
            return format!("{count} {}", if count == 1 { "marca" } else { "marques" });
        }
        if self == Self::Vietnamese {
            format!("{count} dấu")
        } else {
            format!("{count} {}", if count == 1 { "mark" } else { "marks" })
        }
    }

    pub(super) fn bookmark_page(self, page: usize, total: usize) -> String {
        if self == Self::Catalan {
            return format!("{page} de {total}");
        }
        if self == Self::Vietnamese {
            format!("{page} trên {total}")
        } else {
            format!("{page} of {total}")
        }
    }

    pub(super) fn bookmark_delete_selected_text(self, count: usize, notes: bool) -> String {
        let noun = if notes { "notes" } else { "marks" };
        if self == Self::Catalan {
            let (article, noun) = if notes {
                ("les", "notes")
            } else {
                ("les", "marques")
            };
            return format!(
                "Vols suprimir {article} {count} {noun} seleccionades d’aquest llibre?"
            );
        }
        if self == Self::Vietnamese {
            let noun = if notes { "ghi chú" } else { "dấu" };
            return format!("Xóa {count} {noun} đã chọn trong sách này?");
        }
        format!("Delete {count} selected {noun} in this book?")
    }

    /// Fixed document-search chrome; never pass a query or result excerpt here.
    pub(super) fn document_search_text<'a>(self, english: &'a str) -> &'a str {
        match self {
            Self::Japanese | Self::Spanish => return self.text(english),
            Self::Catalan => {
                return catalan::CATALAN_SEARCH_LABELS
                    .iter()
                    .find_map(|(source, translated)| (*source == english).then_some(*translated))
                    .unwrap_or_else(|| self.text(english));
            }
            Self::Arabic => {
                return ARABIC_SEARCH_LABELS
                    .iter()
                    .find_map(|(source, translated)| (*source == english).then_some(*translated))
                    .unwrap_or_else(|| self.text(english));
            }
            Self::Vietnamese => {}
            Self::English => return english,
        }
        match english {
            "Find in book" => "Tìm trong sách",
            "Search results" => "Kết quả tìm kiếm",
            "Chapter results" => "Kết quả trong chương",
            "Search text" => "Văn bản cần tìm",
            "Regular expression" => "Biểu thức chính quy",
            "Find all" => "Tìm tất cả",
            "Match case on" => "Phân biệt hoa thường: bật",
            "Match case off" => "Phân biệt hoa thường: tắt",
            "Ignore accents" => "Bỏ qua dấu",
            "Back" => "Quay lại",
            "Cancel" => "Hủy",
            "Cancel search" => "Hủy tìm kiếm",
            "Previous" => "Trước",
            "Next" => "Tiếp",
            "From start" => "Từ đầu",
            "From end" => "Từ cuối",
            "Results" => "Kết quả",
            "Search result options" => "Tùy chọn kết quả tìm kiếm",
            "All results" => "Tất cả kết quả",
            "Results in current chapter" => "Kết quả trong chương hiện tại",
            "Focus results near current page" => "Đến kết quả gần trang hiện tại",
            "Return to original page" => "Về trang ban đầu",
            "Done" => "Xong",
            "Search match" => "Kết quả tìm kiếm",
            "Close search" => "Đóng tìm kiếm",
            "Searching pages" => "Đang tìm trong các trang",
            "Searching earlier text" => "Đang tìm phần văn bản trước",
            "Searching later text" => "Đang tìm phần văn bản sau",
            "No match found. Some pages could not be searched" => {
                "Không tìm thấy kết quả. Một số trang không thể tìm kiếm"
            }
            "No earlier matching page" => "Không có trang khớp trước đó",
            "No later matching page" => "Không có trang khớp tiếp theo",
            "Showing the first 5,000 matches on this page" => {
                "Đang hiện 5.000 kết quả đầu tiên trên trang này"
            }
            "Search result memory limit reached" => "Đã đạt giới hạn bộ nhớ kết quả tìm kiếm",
            "Showing first 5,000 matches" => "Đang hiện 5.000 kết quả đầu tiên",
            "Some chapters could not be searched" => "Một số chương không thể tìm kiếm",
            "Search incomplete" => "Tìm kiếm chưa đầy đủ",
            "Search incomplete · Details" => "Tìm chưa đầy đủ · Chi tiết",
            "Incomplete · Details" => "Chưa đủ · Chi tiết",
            "Details" => "Chi tiết",
            "Search details" => "Chi tiết tìm kiếm",
            "Scanned skips (at least)" => "Đã bỏ qua (ít nhất)",
            "5,000 limit" => "Giới hạn 5.000",
            "Memory limit" => "Giới hạn bộ nhớ",
            "Search stopped" => "Đã dừng tìm kiếm",
            "Search failed" => "Tìm kiếm thất bại",
            "More may be unsearched" => "Có thể còn chương chưa tìm",
            "No matches" => "Không có kết quả phù hợp",
            "No recent searches" => "Chưa có tìm kiếm gần đây",
            "Searching chapters" => "Đang tìm kiếm trong các chương",
            "Some pages could not be searched" => "Không thể tìm kiếm một số trang",
            "This document has no embedded text to search" => {
                "Tài liệu này không có văn bản nhúng để tìm kiếm"
            }
            "This document has no searchable text layer" => {
                "Tài liệu này không có lớp văn bản có thể tìm kiếm"
            }
            "No earlier match" => "Không có kết quả trước đó",
            "No later match" => "Không có kết quả tiếp theo",
            _ => english,
        }
    }

    pub(super) fn matching_page(self, page: usize, total: usize) -> String {
        if self == Self::Japanese {
            return format!("該当ページ {page} / {total}");
        }
        if self == Self::Vietnamese {
            format!("Trang khớp {page} trên {total}")
        } else {
            format!("Matching page {page} of {total}")
        }
    }

    pub(super) fn search_match_count(self, ordinal: usize, total: usize, found: bool) -> String {
        if self == Self::Japanese {
            return if found {
                format!("{ordinal} / {total} 件目を確認済み")
            } else {
                format!("{ordinal} / {total} 件目")
            };
        }
        if self == Self::Vietnamese {
            format!(
                "Kết quả {ordinal} trên {total}{}",
                if found { " đã tìm" } else { "" }
            )
        } else {
            format!(
                "Match {ordinal} of {total}{}",
                if found { " found" } else { "" }
            )
        }
    }

    pub(super) fn search_result_range(
        self,
        first: usize,
        last: usize,
        total: usize,
        more: bool,
    ) -> String {
        if self == Self::Japanese {
            format!(
                "{first}–{last} / {total}件{}",
                if more { "以上" } else { "" }
            )
        } else {
            format!("{first}–{last} of {total}{}", if more { "+" } else { "" })
        }
    }

    /// Translate only fixed Search settings labels and statuses.
    pub(super) fn search_settings_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Japanese {
            return self.text(english);
        }
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = SEARCH_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn search_settings_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Japanese {
            return Self::japanese_english(label).unwrap_or(label);
        }
        if self == Self::Vietnamese {
            if let Some((english, _)) = SEARCH_SETTINGS_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    /// Fixed labels in the shared reading-settings numeric picker.
    pub(super) fn numeric_picker_text<'a>(self, english: &'a str) -> &'a str {
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        match english {
            "Rows per page" => "Số hàng mỗi trang",
            "Entry font size" => "Cỡ chữ mục",
            "Bookmark font size" => "Cỡ chữ dấu trang",
            "Max lines per bookmark" => "Số dòng tối đa mỗi dấu trang",
            "Words in context" => "Số từ ngữ cảnh",
            "Results per page" => "Kết quả mỗi trang",
            "Max lines per result" => "Số dòng tối đa mỗi kết quả",
            "Book author width" => "Độ rộng tên tác giả",
            "Book title width" => "Độ rộng tên sách",
            "Chapter title width" => "Độ rộng tên chương",
            "Disabled" => "Đã tắt",
            "Default" => "Mặc định",
            "Automatic" => "Tự động",
            "Disable" => "Tắt",
            "Close" => "Đóng",
            "Cancel" => "Hủy",
            "Apply" => "Áp dụng",
            "Set" => "Đặt",
            "Margin in pixels; maximum is one quarter of the page edge" => {
                "Lề theo pixel; tối đa bằng một phần tư cạnh trang"
            }
            "Enter left,right pixels; each is limited to one quarter of the short page edge" => {
                "Nhập lề trái,phải theo pixel; mỗi lề tối đa bằng một phần tư cạnh ngắn của trang"
            }
            _ => english,
        }
    }

    /// Render fixed numeric bounds while retaining the values and units.
    pub(super) fn numeric_picker_range(self, min: &str, max: &str, width: bool) -> String {
        let bounds = if self == Self::Vietnamese {
            format!("{min} đến {max}")
        } else {
            format!("{min} to {max}")
        };
        if width {
            if self == Self::Vietnamese {
                format!("{bounds} của chiều rộng màn hình")
            } else {
                format!("{bounds} of screen width")
            }
        } else {
            bounds
        }
    }

    /// Reader-owned library controls and prefixes, never filenames or queries.
    pub(super) fn library_view_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Japanese {
            return self.text(english);
        }
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        match english {
            "Recently read" => "Đọc gần đây",
            "Favorites" => "Yêu thích",
            "Book shortcuts" => "Lối tắt sách",
            "Find a document" => "Tìm tài liệu",
            "Folder order" => "Thứ tự thư mục",
            "Library layout" => "Bố cục thư viện",
            "Show book titles and authors" => "Hiện tên sách và tác giả",
            "Rows show the title, author, series and pages left instead of the file name" => {
                "Dòng hiện tên sách, tác giả, bộ sách và số trang còn lại thay cho tên tệp"
            }
            "pages left" => "trang còn lại",
            "Date modified" => "Ngày sửa đổi",
            "Newest first" => "Mới nhất trước",
            "Home" => "Thư mục chính",
            "Home folder" => "Thư mục chính",
            "Set as home folder" => "Đặt làm thư mục chính",
            "Reset home folder" => "Đặt lại thư mục chính",
            "Home is {folder}; use Documents" => "Thư mục chính là {folder}; dùng Documents",
            "Shorten home folder" => "Rút gọn thư mục chính",
            "Lock home folder" => "Khóa thư mục chính",
            "Show collection mark" => "Hiện dấu bộ sưu tập",
            "Show hint for books with description" => "Đánh dấu sách có mô tả",
            "Show progress in mosaic mode" => "Hiện tiến độ ở dạng lưới bìa",
            "Flash when displaying covers" => "Nháy màn hình khi hiện bìa",
            "Authors" => "Tác giả",
            "By author, then title" => "Theo tác giả, rồi tên sách",
            "Series" => "Bộ sách",
            "By series and number" => "Theo bộ sách và số thứ tự",
            "Keywords" => "Từ khóa",
            "By keywords, then title" => "Theo từ khóa, rồi tên sách",
            "Rating" => "Đánh giá",
            "Highest rated first" => "Đánh giá cao nhất trước",
            "Percent, unopened first" => "Phần trăm, sách chưa mở trước",
            "Unopened books, then the least read" => "Sách chưa mở, rồi sách đọc ít nhất",
            "Percent, unopened last" => "Phần trăm, sách chưa mở sau cùng",
            "The least read first, unopened books last" => {
                "Sách đọc ít nhất trước, sách chưa mở sau cùng"
            }
            "Folders mixed with files" => "Thư mục xen lẫn tệp",
            "Show all files from subfolders" => "Hiện mọi tệp trong thư mục con",
            "Letter, page number or search" => "Chữ cái, số trang hoặc từ cần tìm",
            "Go" => "Đi",
            "Series in rows" => "Bộ sách trong dòng",
            "Progress in rows" => "Tiến độ trong dòng",
            "After the author" => "Sau tác giả",
            "After the title" => "Sau tên sách",
            "Hidden" => "Ẩn",
            "Pages left" => "Trang còn lại",
            "Pages read" => "Trang đã đọc",
            "Percent" => "Phần trăm",
            "File size" => "Kích thước tệp",
            "Smallest first · Browse only" => "Nhỏ nhất trước · Chỉ khi duyệt",
            "Book title" => "Tên sách",
            "By each book's title" => "Theo tên của từng sách",
            "Ask before opening a file" => "Hỏi trước khi mở tệp",
            "Open" => "Mở",
            "Open this file?" => "Mở tệp này?",
            "Start with" => "Mở đầu bằng",
            "Last book" => "Sách đọc gần nhất",
            "Show books" => "Hiện sách",
            "folder" => "thư mục",
            "folders" => "thư mục",
            "book" => "sách",
            "books" => "sách",
            "Mosaic columns in portrait" => "Số cột lưới bìa khi đứng",
            "Mosaic columns in landscape" => "Số cột lưới bìa khi nằm ngang",
            "Show cover in Library" => "Hiện bìa trong Thư viện",
            "Off · the file icon is shown" => "Tắt · hiện biểu tượng tệp",
            "On" => "Bật",
            "Refresh cover" => "Làm mới bìa",
            "Show title and author in Library" => "Hiện tên sách và tác giả trong Thư viện",
            "Off · the file name is shown" => "Tắt · hiện tên tệp",
            "The cover will be read again" => "Bìa sẽ được đọc lại",
            "Finished" => "Đã đọc xong",
            "Back" => "Quay lại",
            "Back to source folder" => "Quay lại thư mục nguồn",
            "Choose book cover" => "Chọn bìa sách",
            "Image · Use as this book's cover" => "Hình ảnh · Dùng làm bìa sách này",
            "Return to the book's original folder" => "Trở lại thư mục ban đầu của sách",
            "Tap an image to use it as this book's cover" => {
                "Chạm vào hình ảnh để dùng làm bìa sách này"
            }
            "Title, author or filename" => "Tên sách, tác giả hoặc tên tệp",
            "Natural name" => "Tên theo số",
            "Compare numbers by value" => "So sánh số theo giá trị",
            "File name" => "Tên tệp",
            "Compare names alphabetically" => "So sánh tên theo bảng chữ cái",
            "File type" => "Loại tệp",
            "Group files by extension" => "Nhóm tệp theo phần mở rộng",
            "Last read" => "Lần đọc cuối",
            "Unopened, then oldest reads · Browse only" => "Chưa mở, rồi cũ nhất · Chỉ khi duyệt",
            "Newest first · Browse only" => "Mới nhất trước · Chỉ khi duyệt",
            "Reading progress" => "Tiến độ đọc",
            "Finished first · Lowest active progress first" => {
                "Đã đọc xong trước · Tiến độ thấp trước"
            }
            "Highest progress first · Finished last" => "Tiến độ cao trước · Đã đọc xong cuối",
            "Selected" => "Đã chọn",
            "Details" => "Chi tiết",
            "Cover mosaic" => "Lưới bìa sách",
            "Rows with file type, size and reading status" => {
                "Danh sách có loại tệp, dung lượng và trạng thái đọc"
            }
            "Three-column covers with file and folder tiles" => {
                "Bìa sách ba cột cùng ô thư mục và tệp"
            }
            "Reverse order" => "Đảo thứ tự",
            "On" => "Bật",
            "Off" => "Tắt",
            "Folder" => "Thư mục",
            "Protected · Open in Kindle Library" => "Được bảo vệ · Mở trong Thư viện Kindle",
            "Too large for Reader" => "Quá lớn đối với Reader",
            "Open in Kindle Library" => "Mở trong Thư viện Kindle",
            "Not supported in Reader" => "Reader không hỗ trợ",
            "Read this book" => "Đọc sách này",
            "EPUB · Extracted publication" => "EPUB · Sách đã giải nén",
            "pages read" => "trang đã đọc",
            "pages" => "trang",
            "Pages read unavailable" => "Không có dữ liệu số trang đã đọc",
            "Opened" => "Đã mở",
            "Unopened" => "Chưa mở",
            "In progress" => "Đang đọc",
            "On hold" => "Tạm dừng",
            "Finished" => "Đã đọc xong",
            "Exit" => "Thoát",
            "Documents" => "Tài liệu",
            "Search results" => "Kết quả tìm kiếm",
            "Clear" => "Xóa",
            "Up" => "Lên",
            "Find" => "Tìm",
            "Organize" => "Sắp xếp",
            "Controls" => "Điều khiển",
            "Reading data" => "Dữ liệu đọc",
            "Sort" => "Thứ tự",
            "View" => "Giao diện",
            "Continue reading" => "Đọc tiếp",
            "This folder is empty." => "Thư mục này trống.",
            "No documents match your search." => "Không tìm thấy tài liệu phù hợp.",
            "Previous" => "Trước",
            "Next" => "Tiếp",
            "Showing part of this folder" => "Chỉ hiện một phần thư mục này",
            _ => english,
        }
    }

    /// Fixed controls in the main saved-highlight popup views only.
    pub(super) fn saved_highlight_text<'a>(self, english: &'a str) -> &'a str {
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        match english {
            "Overlapping highlights" => "Đoạn tô sáng chồng nhau",
            "Details" => "Chi tiết",
            "Note" => "Ghi chú",
            "Highlight" => "Đoạn tô sáng",
            "Close" => "Đóng",
            "Previous" => "Trước",
            "Next" => "Tiếp",
            "Edit" => "Sửa",
            "Actions" => "Tùy chọn",
            "Plain text" => "Văn bản thuần",
            "Formatted" => "Có định dạng",
            "Edit note" => "Sửa ghi chú",
            "Add note" => "Thêm ghi chú",
            "Edit text" => "Sửa văn bản",
            "Reset text" => "Đặt lại văn bản",
            "Extend" => "Mở rộng",
            "Start -" => "Đầu -",
            "Start +" => "Đầu +",
            "End -" => "Cuối -",
            "End +" => "Cuối +",
            "Tap moves by word; hold switches to character steps while scrolling" => {
                "Chạm để di chuyển theo từ; giữ để chuyển sang ký tự khi cuộn"
            }
            "Character steps active; hold again for word steps" => {
                "Đang di chuyển theo ký tự; giữ lần nữa để di chuyển theo từ"
            }
            "Reset edited text to adjust the source boundaries" => {
                "Đặt lại văn bản đã sửa để điều chỉnh ranh giới gốc"
            }
            "Style" => "Kiểu",
            "Lighten" => "Làm sáng",
            "Underline" => "Gạch dưới",
            "Strikethrough" => "Gạch ngang",
            "Invert" => "Đảo màu",
            "Remove note" => "Xóa ghi chú",
            "Remove highlight" => "Xóa tô sáng",
            "Highlight style" => "Kiểu tô sáng",
            "New highlights in this book" => "Đoạn tô sáng mới trong sách",
            "Highlight color" => "Màu tô sáng",
            "Note marker" => "Dấu ghi chú",
            "Update all highlights?" => "Cập nhật mọi đoạn tô sáng?",
            "Remove note?" => "Xóa ghi chú?",
            "Remove highlight?" => "Xóa tô sáng?",
            "Gray highlight opacity" => "Độ đậm vùng tô xám",
            "Gray selection opacity" => "Độ đậm vùng chọn xám",
            "Highlight line height" => "Chiều cao vùng tô",
            "Color" => "Màu",
            "None" => "Không",
            "Side line" => "Đường bên",
            "Side mark" => "Dấu bên",
            "Red" => "Đỏ",
            "Orange" => "Cam",
            "Yellow" => "Vàng",
            "Green" => "Xanh lá",
            "Olive" => "Ô liu",
            "Cyan" => "Xanh lơ",
            "Blue" => "Xanh dương",
            "Purple" => "Tím",
            "Gray" => "Xám",
            "Selection color · On" => "Màu vùng chọn · Bật",
            "Selection color · Off" => "Màu vùng chọn · Tắt",
            "Apply to all highlights" => "Áp dụng cho mọi đoạn tô sáng",
            "Use reader default" => "Dùng mặc định Reader",
            "Set reader default" => "Đặt mặc định Reader",
            "Default" => "Mặc định",
            "Back" => "Quay lại",
            "Cancel" => "Hủy",
            "Apply" => "Áp dụng",
            "The highlighted passage will stay in your book." => {
                "Đoạn được tô sáng vẫn còn trong sách của bạn."
            }
            "The passage highlight and its note will be removed." => {
                "Phần tô sáng của đoạn văn và ghi chú của nó sẽ bị xóa."
            }
            _ => english,
        }
    }

    /// Keep the selected values/count and confirmation consequences explicit.
    pub(super) fn saved_highlight_apply_all(
        self,
        style: &str,
        color: &str,
        count: usize,
    ) -> String {
        if self == Self::Vietnamese {
            format!(
                "Áp dụng {} và {} cho tất cả {count} đoạn tô sáng? Ghi chú, vị trí và ngày tạo vẫn được giữ.",
                self.saved_highlight_text(style),
                self.saved_highlight_text(color)
            )
        } else {
            format!(
                "Apply {style} and {color} to all {count} highlights? Notes, positions and creation dates are kept."
            )
        }
    }

    /// Fixed footnote/link controls only; never pass document text or addresses.
    pub(super) fn navigation_popup_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Arabic {
            return self.text(english);
        }
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        match english {
            "Footnote" => "Chú thích",
            "Close" => "Đóng",
            "Open in book" => "Mở trong sách",
            "Look up" => "Tra cứu",
            "Scan link" => "Quét liên kết",
            "Back" => "Quay lại",
            "Link address" => "Địa chỉ liên kết",
            "Copy" => "Sao chép",
            "QR code" => "Mã QR",
            "Next" => "Tiếp",
            "Read online" => "Đọc trực tuyến",
            "Read saved EPUB" => "Đọc EPUB đã lưu",
            "This article has a saved EPUB in Documents." => {
                "Bài viết này có EPUB đã lưu trong Documents."
            }
            _ => english,
        }
    }

    /// Fixed Skim overlay labels, never chapter or publisher page labels.
    pub(super) fn skim_text<'a>(self, english: &'a str) -> &'a str {
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        match english {
            "Skim" => "Đọc lướt",
            "Marks" => "Dấu",
            "Mark browsing" => "Duyệt dấu",
            "Swipe or use page keys to browse marks" => "Vuốt hoặc dùng nút trang để duyệt dấu",
            "Page" => "Trang",
            "of" => "trên",
            "No open document" => "Chưa mở tài liệu",
            "Chapter back" => "Chương trước",
            "Mark back" => "Dấu trước",
            "Saved" => "Đã lưu",
            "Save page" => "Lưu trang",
            "Mark next" => "Dấu tiếp",
            "Chapter next" => "Chương tiếp",
            "Previous  ›" => "Trước  ›",
            "‹  Previous" => "‹  Trước",
            "Go to" => "Đến trang",
            "Page preview" => "Xem trước trang",
            "‹  Next" => "‹  Tiếp",
            "Next  ›" => "Tiếp  ›",
            "Cancel" => "Hủy",
            "Origin" => "Vị trí gốc",
            "Waiting…" => "Đang chờ…",
            "Read here" => "Đọc tại đây",
            "No earlier saved mark" => "Không có dấu đã lưu trước đó",
            "No later saved mark" => "Không có dấu đã lưu tiếp theo",
            "No earlier page bookmark" => "Không có dấu trang trước đó",
            "No later page bookmark" => "Không có dấu trang tiếp theo",
            "Finding page bookmark" => "Đang tìm dấu trang",
            "Finding saved mark" => "Đang tìm dấu đã lưu",
            "Saved marks changed; try again" => "Dấu đã lưu đã thay đổi; hãy thử lại",
            "Folder book changed or cannot be safely checked" => {
                "Sách thư mục đã đổi hoặc không thể kiểm tra an toàn"
            }
            "The book or bookmarks changed; try again" => "Sách hoặc dấu trang đã đổi; hãy thử lại",
            "The book changed; try again" => "Sách đã thay đổi; hãy thử lại",
            "The open PDF changed; reopen it before navigating saved marks" => {
                "PDF đang mở đã thay đổi; hãy mở lại trước khi tới dấu đã lưu"
            }
            "The book or reading settings changed; try again" => {
                "Sách hoặc cài đặt đọc đã đổi; hãy thử lại"
            }
            "Bookmarks exceed the search memory limit" => "Dấu trang vượt giới hạn bộ nhớ tìm kiếm",
            "Unable to start bookmark search" => "Không thể bắt đầu tìm dấu trang",
            "Previous bookmark search is still stopping" => "Lượt tìm dấu trang trước đang dừng",
            "Bookmark search stopped" => "Tìm dấu trang đã dừng",
            "A bookmarked chapter could not be checked" => "Không thể kiểm tra chương có dấu trang",
            "This book cannot be verified for bookmark navigation" => {
                "Không thể xác minh sách để chuyển dấu trang"
            }
            "The bookmarked page changed; try again" => "Trang đã đánh dấu thay đổi; hãy thử lại",
            "Saved mark location is unavailable" => "Vị trí dấu đã lưu không khả dụng",
            _ => english,
        }
    }

    /// Fixed Page Browser labels, never book chapters or publisher labels.
    pub(super) fn overview_text<'a>(self, english: &'a str) -> &'a str {
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        match english {
            "Pages" => "Trang",
            "Back" => "Quay lại",
            "Grid" => "Lưới",
            "Page browser grid" => "Lưới duyệt trang",
            "Return to book" => "Về trang đọc",
            "Page browser help" => "Trợ giúp duyệt trang",
            "Help" => "Trợ giúp",
            "Tap a thumbnail to read. Hold it to bookmark or show page actions." => {
                "Chạm ảnh thu nhỏ để đọc. Giữ để đánh dấu hoặc xem tùy chọn trang."
            }
            "Swipe vertically for one row, horizontally or use page buttons for a screen." => {
                "Vuốt dọc để chuyển một hàng; vuốt ngang hoặc nhấn nút trang để chuyển một màn hình."
            }
            "Swipe along the top or left edge to change the grid columns or rows." => {
                "Vuốt dọc mép trên hoặc mép trái để đổi số cột hoặc hàng."
            }
            "Tap or drag the ribbon to browse. Hold it to open the book map." => {
                "Chạm hoặc kéo thanh để duyệt. Giữ thanh để mở sơ đồ sách."
            }
            "The handle is browsing; the caret is reading. Squares show page or chapter history." => {
                "Nút kéo là vị trí đang duyệt; mũi tên là vị trí đọc. Ô vuông là lịch sử trang hoặc chương."
            }
            "Ribbon: gray highlight, black note, tall bookmark. Reflow marks show starting chapters." => {
                "Thanh duyệt: xám là tô sáng, đen là ghi chú, vạch cao là dấu trang. Sách dàn trang lại hiện chương bắt đầu."
            }
            "Numbers and chapter levels save per book. Defaults apply to page numbers." => {
                "Số trang và cấp chương được lưu theo sách. Mặc định áp dụng cho số trang."
            }
            "Done" => "Xong",
            "Thumbnail columns" => "Số cột ảnh thu nhỏ",
            "Thumbnail rows" => "Số hàng ảnh thu nhỏ",
            "Thumbnail page numbers" => "Số trang ảnh thu nhỏ",
            "Chapter levels" => "Cấp chương",
            "Save number default" => "Lưu mặc định số trang",
            "Use default numbers" => "Dùng số trang mặc định",
            "Preload next/prev thumbnails" => "Tải trước ảnh trang kế tiếp/trước đó",
            "None" => "Không",
            "Row start" => "Đầu hàng",
            "All" => "Tất cả",
            "Set as default" => "Đặt mặc định",
            "Use default" => "Dùng mặc định",
            "Default saved" => "Đã lưu mặc định",
            "Reading" => "Đang đọc",
            "Page browser on tap" => "Chạm để duyệt trang",
            "Page" => "Trang",
            "Hidden" => "Đã ẩn",
            "Preview unavailable" => "Không có bản xem trước",
            "Previous" => "Trước",
            "Prev chapter" => "Chương trước",
            "Next" => "Tiếp",
            "Next chapter" => "Chương tiếp",
            "Skim pages" => "Lướt trang",
            "Skim chapters" => "Lướt chương",
            "of" => "trên",
            _ => english,
        }
    }

    pub(super) fn overview_page_count(self, count: usize) -> String {
        if self == Self::Vietnamese {
            format!("{count} trang")
        } else {
            format!("{count} pages")
        }
    }

    /// Fixed Book Map labels; chapter and publisher labels remain untouched.
    pub(super) fn book_map_text<'a>(self, english: &'a str) -> &'a str {
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        match english {
            "Book map" => "Sơ đồ sách",
            "Book map settings" => "Cài đặt sơ đồ sách",
            "Settings" => "Cài đặt",
            "On" => "Bật",
            "Off" => "Tắt",
            "Alternative theme" => "Chủ đề thay thế",
            "Focus on current page when opened" => "Mở tại trang đang đọc",
            "Flat page view" => "Xem từng trang riêng",
            "Page browser on tap" => "Mở trình duyệt trang khi chạm",
            "10-page markers off" => "Tắt dấu mốc 10 trang",
            "Small marker every 10 pages" => "Dấu nhỏ mỗi 10 trang",
            "Large marker every 10 pages" => "Dấu lớn mỗi 10 trang",
            "Markers every 5 and 10 pages" => "Dấu mốc mỗi 5 và 10 trang",
            "Current page" => "Trang hiện tại",
            "Hide chapter headings" => "Ẩn tiêu đề chương",
            "Initial view" => "Khung nhìn ban đầu",
            "On · individual pages" => "Bật · từng trang",
            "Off · grouped pages" => "Tắt · nhóm trang",
            "Off · open page directly" => "Tắt · mở thẳng trang",
            "Selected" => "Đã chọn",
            "Includes this session" => "Có phiên này",
            "Pinned location" => "Vị trí đã ghim",
            "Reading time (partial)" => "Thời gian đọc (một phần)",
            "Book map help" => "Trợ giúp sơ đồ sách",
            "Return to book" => "Về trang đọc",
            "Help" => "Trợ giúp",
            "Done" => "Xong",
            "Tap a group to zoom. Tap one page to preview or read it." => {
                "Chạm nhóm để phóng to. Chạm một trang để xem trước hoặc đọc."
            }
            "Page buttons move groups. Back returns to the prior view." => {
                "Dùng nút trang để chuyển nhóm. Quay lại mở màn hình trước."
            }
            "Bookmark, marker and pencil icons indicate bookmarks, highlights and notes." => {
                "Biểu tượng dấu trang, bút tô và bút chì biểu thị dấu trang, tô sáng và ghi chú."
            }
            "Reading-time bars show visits; gray includes this session when known." => {
                "Thanh thời gian cho biết lượt đọc; màu xám có lượt trong phiên này khi xác định được."
            }
            "Filled numbered badges are previous locations; outlines are next locations." => {
                "Ô số đặc là vị trí trước; ô có viền là vị trí sau."
            }
            "Triangle: reading page. Small outline: browser focus. Shading: hidden pages." => {
                "Tam giác: trang đang đọc. Ô viền nhỏ: trang đang duyệt. Nền xám: trang ẩn."
            }
            "In a crowded slot, a note icon can replace a highlight icon." => {
                "Khi ô chật, biểu tượng ghi chú có thể thay biểu tượng tô sáng."
            }
            "Return to book closes nested maps without moving the reading page." => {
                "Về trang đọc đóng các sơ đồ lồng nhau mà không đổi trang đang đọc."
            }
            "Back" => "Quay lại",
            "Pages" => "Trang",
            "Reading page" => "Trang đang đọc",
            "Reading time" => "Thời gian đọc",
            "Gray: this session" => "Xám: phiên này",
            "Filled: previous; outline: next" => "Đặc: vị trí trước; viền: vị trí sau",
            "Map focus" => "Vị trí đang chọn",
            "Hidden" => "Đã ẩn",
            "Includes hidden pages" => "Có trang bị ẩn",
            "Current position" => "Vị trí hiện tại",
            "Checking saved marks" => "Đang kiểm tra dấu đã lưu",
            "Bookmarks" => "Dấu trang",
            "Highlights" => "Đoạn tô sáng",
            "Notes" => "Ghi chú",
            "No entries" => "Không có mục",
            "Previous" => "Trước",
            "Show all chapter levels" => "Hiện mọi cấp chương",
            "Show top-level headings" => "Hiện tiêu đề cấp cao nhất",
            "Next" => "Tiếp",
            _ => english,
        }
    }

    /// Fixed annotation detail and note-editor labels only.
    pub(super) fn annotation_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Japanese {
            return self.text(english);
        }
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        match english {
            "Highlight" => "Đoạn tô sáng",
            "Remove highlight?" => "Xóa tô sáng?",
            "Add note" => "Thêm ghi chú",
            "Edit note" => "Sửa ghi chú",
            "Edit highlighted text" => "Sửa văn bản tô sáng",
            "Back" => "Quay lại",
            "Read passage" => "Đọc đoạn văn",
            "Reset highlighted text" => "Đặt lại văn bản tô sáng",
            "Extend highlight" => "Mở rộng vùng tô sáng",
            "Remove highlight" => "Xóa tô sáng",
            "Chapter" => "Chương",
            "Remove highlight and note" => "Xóa tô sáng và ghi chú",
            "Keep highlight" => "Giữ vùng tô sáng",
            "Note text" => "Nội dung ghi chú",
            "Save" => "Lưu",
            _ => english,
        }
    }

    pub(super) fn chapter_navigation_fixed<'a>(self, english: &'a str) -> &'a str {
        let labels = match self {
            Self::Vietnamese => CHAPTER_NAVIGATION_LABELS,
            Self::Catalan => catalan::CATALAN_CHAPTER_NAVIGATION_LABELS,
            Self::Arabic => ARABIC_CHAPTER_NAVIGATION_LABELS,
            _ => return self.supplement(english).unwrap_or(english),
        };
        if let Some((_, translated)) = labels.iter().find(|(key, _)| *key == english) {
            return translated;
        }
        self.supplement(english).unwrap_or(english)
    }

    /// This screen generates levels and heading counts from numeric indices.
    pub(super) fn chapter_navigation_text(self, english: &str) -> String {
        if self == Self::Vietnamese {
            if let Some(number) = english.strip_prefix("Contents level ")
                && !number.is_empty()
                && number.bytes().all(|byte| byte.is_ascii_digit())
            {
                return format!("Cấp mục lục {number}");
            }
            if let Some(number) = english
                .strip_suffix(" headings")
                .or_else(|| english.strip_suffix(" heading"))
                && !number.is_empty()
                && number.bytes().all(|byte| byte.is_ascii_digit())
            {
                return format!("{number} tiêu đề");
            }
        }
        if self == Self::Catalan {
            if let Some(number) = english.strip_prefix("Contents level ")
                && !number.is_empty()
                && number.bytes().all(|byte| byte.is_ascii_digit())
            {
                return format!("Nivell de l'índex {number}");
            }
            if let Some(number) = english
                .strip_suffix(" headings")
                .or_else(|| english.strip_suffix(" heading"))
                && !number.is_empty()
                && number.bytes().all(|byte| byte.is_ascii_digit())
            {
                return if number == "1" {
                    "1 títol".to_owned()
                } else {
                    format!("{number} títols")
                };
            }
        }
        if self == Self::Arabic {
            let digits =
                |value: &str| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
            if let Some(number) = english.strip_prefix("Contents level ")
                && digits(number)
            {
                return format!("مستوى المحتويات {number}");
            }
            if let Some(number) = english
                .strip_suffix(" headings")
                .or_else(|| english.strip_suffix(" heading"))
                && digits(number)
            {
                return format!("عدد العناوين: {number}");
            }
        }
        self.chapter_navigation_fixed(english).to_owned()
    }

    pub(super) fn chapter_navigation_english(self, label: &str) -> String {
        if self == Self::Vietnamese {
            if let Some(number) = label.strip_prefix("Cấp mục lục ")
                && !number.is_empty()
                && number.bytes().all(|byte| byte.is_ascii_digit())
            {
                return format!("Contents level {number}");
            }
            if let Some((english, _)) = CHAPTER_NAVIGATION_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return (*english).to_owned();
            }
        }
        if self == Self::Catalan {
            if let Some(number) = label.strip_prefix("Nivell de l'índex ")
                && !number.is_empty()
                && number.bytes().all(|byte| byte.is_ascii_digit())
            {
                return format!("Contents level {number}");
            }
            if let Some(number) = label
                .strip_suffix(" títols")
                .or_else(|| label.strip_suffix(" títol"))
                && !number.is_empty()
                && number.bytes().all(|byte| byte.is_ascii_digit())
            {
                return if number == "1" {
                    "1 heading".to_owned()
                } else {
                    format!("{number} headings")
                };
            }
            if let Some((english, _)) = catalan::CATALAN_CHAPTER_NAVIGATION_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return (*english).to_owned();
            }
        }
        if self == Self::Arabic {
            let digits =
                |value: &str| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
            if let Some(number) = label.strip_prefix("مستوى المحتويات ")
                && digits(number)
            {
                return format!("Contents level {number}");
            }
            if let Some(number) = label.strip_prefix("عدد العناوين: ")
                && digits(number)
            {
                return format!("{number} headings");
            }
            if let Some((english, _)) = ARABIC_CHAPTER_NAVIGATION_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return (*english).to_owned();
            }
        }
        label.to_owned()
    }

    pub(super) fn contents_settings_text(self, english: &str) -> String {
        if self == Self::Vietnamese {
            if let Some(number) = english
                .strip_prefix("Automatic (")
                .and_then(|s| s.strip_suffix(')'))
                && !number.is_empty()
                && number.bytes().all(|byte| byte.is_ascii_digit())
            {
                return format!("Tự động ({number})");
            }
            if let Some((_, vietnamese)) = CONTENTS_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return (*vietnamese).to_owned();
            }
        }
        if self == Self::Arabic {
            if let Some(number) = english
                .strip_prefix("Automatic (")
                .and_then(|value| value.strip_suffix(')'))
                && !number.is_empty()
                && number.bytes().all(|byte| byte.is_ascii_digit())
            {
                return format!("تلقائي ({number})");
            }
            if let Some((_, arabic)) = ARABIC_CONTENTS_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return (*arabic).to_owned();
            }
        }
        english.to_owned()
    }

    pub(super) fn contents_settings_english(self, label: &str) -> String {
        if self == Self::Vietnamese {
            if let Some((english, _)) = CONTENTS_SETTINGS_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return (*english).to_owned();
            }
        }
        if self == Self::Arabic {
            if let Some(number) = label
                .strip_prefix("تلقائي (")
                .and_then(|value| value.strip_suffix(')'))
                && !number.is_empty()
                && number.bytes().all(|byte| byte.is_ascii_digit())
            {
                return format!("Automatic ({number})");
            }
            if let Some((english, _)) = ARABIC_CONTENTS_SETTINGS_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return (*english).to_owned();
            }
        }
        label.to_owned()
    }

    pub(super) fn numbering_fixed<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = NUMBERING_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    /// Localize generated progress descriptions, retaining every numeric value.
    pub(super) fn numbering_text(self, english: &str) -> String {
        if self == Self::Vietnamese {
            let digits = |s: &str| !s.is_empty() && s.bytes().all(|byte| byte.is_ascii_digit());
            if let Some(number) = english.strip_suffix(" labels supplied by this edition")
                && digits(number)
            {
                return format!("{number} nhãn từ ấn bản này");
            }
            if let Some(number) = english.strip_suffix(" characters per stable page")
                && digits(number)
            {
                return format!("{number} ký tự mỗi trang cố định");
            }
            if let Some((progress, stride)) = english.split_once(" · ")
                && let Some((done, total)) = progress.split_once(" of ")
                && let Some(stride) = stride.strip_suffix(" characters per page")
                && digits(done)
                && digits(total)
                && digits(stride)
            {
                return format!("{done} trên {total} · {stride} ký tự mỗi trang");
            }
        }
        self.numbering_fixed(english).to_owned()
    }

    pub(super) fn numbering_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((english, _)) = NUMBERING_LABELS.iter().find(|(_, value)| *value == label) {
                return english;
            }
        }
        label
    }

    /// Fixed labels surrounding publisher-supplied page data only.
    pub(super) fn publisher_page_text<'a>(self, english: &'a str) -> &'a str {
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        match english {
            "Print edition source" => "Nguồn ấn bản in",
            "Show numbers in footer and margin" => "Hiện số ở chân trang và lề",
            "Continue reading" => "Đọc tiếp",
            _ => english,
        }
    }

    pub(super) fn publisher_page_offer_count(self, count: usize) -> String {
        if self == Self::Vietnamese {
            format!("Ấn bản này cung cấp {count} số trang")
        } else {
            format!("This edition supplies {count} page numbers")
        }
    }

    pub(super) fn publisher_page_position(self, chapter: usize, page: Option<usize>) -> String {
        match (self, page) {
            (Self::Vietnamese, Some(page)) => format!("Chương {chapter} · Trang màn hình {page}"),
            (Self::Vietnamese, None) => format!("Chương {chapter}"),
            (_, Some(page)) => format!("Chapter {chapter} · Screen page {page}"),
            (_, None) => format!("Chapter {chapter}"),
        }
    }

    pub(super) fn reading_guide_fixed<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) =
                READING_GUIDE_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    /// Localize only generated guide-value units, preserving numeric values.
    pub(super) fn reading_guide_text(self, english: &str) -> String {
        if self == Self::Vietnamese {
            let digits = |s: &str| !s.is_empty() && s.bytes().all(|byte| byte.is_ascii_digit());
            if let Some(number) = english.strip_suffix(" of 10")
                && digits(number)
            {
                return format!("{number} trên 10");
            }
            if let Some(number) = english.strip_suffix(" pages")
                && digits(number)
            {
                return format!("{number} trang");
            }
        }
        self.reading_guide_fixed(english).to_owned()
    }

    pub(super) fn reading_guide_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((english, _)) = READING_GUIDE_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    pub(super) fn bottom_typography_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Catalan {
            if let Some((_, translated)) = catalan::CATALAN_BOTTOM_TYPOGRAPHY_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return translated;
            }
        }
        if self == Self::Arabic {
            if let Some((_, arabic)) = ARABIC_BOTTOM_TYPOGRAPHY_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return arabic;
            }
        }
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = BOTTOM_TYPOGRAPHY_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn bottom_typography_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Catalan {
            if let Some((english, _)) = catalan::CATALAN_BOTTOM_TYPOGRAPHY_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        if self == Self::Arabic {
            if let Some((english, _)) = ARABIC_BOTTOM_TYPOGRAPHY_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        if self == Self::Vietnamese {
            if let Some((english, _)) = BOTTOM_TYPOGRAPHY_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    pub(super) fn top_settings_detail<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = TOP_SETTINGS_DETAIL_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn reading_profile_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = READING_PROFILE_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    /// Translate fixed read timer and alarm controls without touching the
    /// user's custom expiry message or generated time values.
    pub(super) fn read_timer_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Catalan {
            return catalan::CATALAN_READ_TIMER_LABELS
                .iter()
                .find_map(|(key, translated)| (*key == english).then_some(*translated))
                .unwrap_or_else(|| self.text(english));
        }
        if self != Self::Vietnamese {
            return self.supplement(english).unwrap_or(english);
        }
        match english {
            "Timer" => "Hẹn giờ",
            "Read timer" => "Hẹn giờ đọc",
            "Set interval" => "Đặt thời lượng",
            "Set alarm" => "Đặt báo thức",
            "Expiry message" => "Thông báo khi hết giờ",
            "Close" => "Đóng",
            "Back" => "Quay lại",
            "Stop timer" => "Dừng hẹn giờ",
            "Timer is off" => "Hẹn giờ đang tắt",
            "On expiry" => "Khi hết giờ",
            "Message" => "Tin nhắn",
            "Notification" => "Thông báo",
            "Nothing" => "Không làm gì",
            "Show in header" => "Hiện trong thanh đầu",
            "Show in footer" => "Hiện trong thanh chân",
            "Repeat interval automatically" => "Tự động lặp lại",
            "Hours" => "Giờ",
            "Minutes" => "Phút",
            "Start timer" => "Bắt đầu hẹn giờ",
            "Preview" => "Xem thử",
            "Save" => "Lưu",
            "New line" => "Dòng mới",
            "Done" => "Xong",
            "Repeat" => "Lặp lại",
            _ => english,
        }
    }

    pub(super) fn hidden_flow_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) =
                HIDDEN_FLOW_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn book_archive_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) =
                BOOK_ARCHIVE_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn collection_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = COLLECTION_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn file_search_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) =
                FILE_SEARCH_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn option_defaults_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = OPTION_DEFAULT_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn confirm_prompt_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = CONFIRM_PROMPT_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn recent_history_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = RECENT_HISTORY_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn book_reset_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = BOOK_RESET_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn book_shortcut_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) =
                BOOK_SHORTCUT_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn footnote_font_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) =
                FOOTNOTE_FONT_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn metadata_settings_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = METADATA_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn metadata_settings_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((english, _)) = METADATA_SETTINGS_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    pub(super) fn vocabulary_settings_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = VOCABULARY_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn library_export_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = LIBRARY_EXPORT_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn reading_backup_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = READING_BACKUP_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn export_settings_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = EXPORT_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn history_reset_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) =
                HISTORY_RESET_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn history_import_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = HISTORY_IMPORT_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn history_month_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) =
                HISTORY_MONTH_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn history_timeline_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = HISTORY_TIMELINE_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn history_progress_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = HISTORY_PROGRESS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn history_report_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = HISTORY_REPORT_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn history_summary_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = HISTORY_SUMMARY_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn history_settings_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = HISTORY_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn book_review_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) =
                BOOK_REVIEW_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn reading_action_feedback<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = READING_ACTION_FEEDBACK
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn history_calendar_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Catalan {
            if let Some((_, catalan)) = catalan::CATALAN_HISTORY_CALENDAR_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return catalan;
            }
        }
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = HISTORY_CALENDAR_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn annotation_exchange_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = ANNOTATION_EXCHANGE_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn annotation_exchange_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((english, _)) = ANNOTATION_EXCHANGE_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    pub(super) fn typography_settings_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = TYPOGRAPHY_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn typography_settings_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((english, _)) = TYPOGRAPHY_SETTINGS_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    pub(super) fn scrolling_settings_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = SCROLLING_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn scrolling_settings_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((english, _)) = SCROLLING_SETTINGS_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    pub(super) fn navigation_settings_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = NAVIGATION_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn navigation_settings_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((english, _)) = NAVIGATION_SETTINGS_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    pub(super) fn page_turn_settings_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = PAGE_TURN_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn page_turn_settings_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((english, _)) = PAGE_TURN_SETTINGS_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    pub(super) fn link_settings_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) =
                LINK_SETTINGS_LABELS.iter().find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn link_settings_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((english, _)) = LINK_SETTINGS_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    pub(super) fn notification_settings_text<'a>(self, english: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((_, vietnamese)) = NOTIFICATION_SETTINGS_LABELS
                .iter()
                .find(|(key, _)| *key == english)
            {
                return vietnamese;
            }
        }
        self.supplement(english).unwrap_or(english)
    }

    pub(super) fn notification_settings_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Vietnamese {
            if let Some((english, _)) = NOTIFICATION_SETTINGS_LABELS
                .iter()
                .find(|(_, value)| *value == label)
            {
                return english;
            }
        }
        label
    }

    pub(super) fn notification_source_count(self, enabled: usize, total: usize) -> String {
        if self == Self::Vietnamese {
            format!("Đã bật {enabled} trên {total} nguồn")
        } else {
            format!("{enabled} of {total} sources on")
        }
    }

    /// Return the canonical English search alias for a known Screen-panel row.
    /// This deliberately excludes user-supplied names and other menu surfaces.
    pub(super) fn screen_row_english<'a>(self, label: &'a str) -> &'a str {
        if self == Self::Japanese {
            return Self::japanese_english(label).unwrap_or(label);
        }
        if self != Self::Vietnamese {
            return label;
        }
        match label {
            "Hướng màn hình" => "Screen orientation",
            "Ngang" => "Landscape",
            "Giữ hướng màn hình" => "Keep orientation",
            "Giao diện sáng tối" => "Interface palette",
            "Màu trang" => "Page colors",
            "Thanh trạng thái trên (lật trang)" => "Top status header (page turns)",
            "Thanh trạng thái trên" => "Top status header",
            "Mặc định cho sách mới" => "Default for new books",
            _ => label,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::catalan;
    use super::*;

    #[test]
    fn quick_display_footer_mode_uses_the_available_locale_catalogs() {
        let modes = [
            "Page numbers",
            "Book progress",
            "Chapter and page",
            "Chapter pages left",
            "Chapter time left",
            "Book time left",
            "Custom items",
            "Minimal",
        ];
        for language in [
            InterfaceLanguage::Vietnamese,
            InterfaceLanguage::Catalan,
            InterfaceLanguage::Arabic,
            InterfaceLanguage::Spanish,
            InterfaceLanguage::Japanese,
        ] {
            for mode in modes {
                assert_ne!(
                    language.status_bar_mode_text(mode),
                    mode,
                    "missing Quick Display footer mode for {language:?}: {mode}"
                );
            }
        }
        assert_eq!(
            InterfaceLanguage::Spanish.status_bar_mode_text("Page numbers"),
            "Números de página"
        );
        assert_eq!(
            InterfaceLanguage::Japanese.status_bar_mode_text("Book progress"),
            "本の進捗"
        );
        assert_eq!(
            InterfaceLanguage::English.status_bar_mode_text("Custom footer label"),
            "Custom footer label"
        );
    }

    #[test]
    fn catalan_chapter_navigation_labels_and_dynamic_counts_reverse_map() {
        for &(english, catalan) in super::catalan::CATALAN_CHAPTER_NAVIGATION_LABELS {
            assert_eq!(
                InterfaceLanguage::Catalan.chapter_navigation_text(english),
                catalan
            );
            assert_eq!(
                InterfaceLanguage::Catalan.chapter_navigation_english(catalan),
                english
            );
        }

        for (english, catalan) in [
            ("Contents level 1", "Nivell de l'índex 1"),
            ("Contents level 12", "Nivell de l'índex 12"),
            ("1 heading", "1 títol"),
            ("12 headings", "12 títols"),
        ] {
            assert_eq!(
                InterfaceLanguage::Catalan.chapter_navigation_text(english),
                catalan
            );
            assert_eq!(
                InterfaceLanguage::Catalan.chapter_navigation_english(catalan),
                english
            );
        }

        assert_eq!(
            InterfaceLanguage::English.chapter_navigation_text("Contents level 3"),
            "Contents level 3"
        );
        assert_eq!(
            InterfaceLanguage::Catalan.chapter_navigation_text("A book's chapter title"),
            "A book's chapter title"
        );
    }

    #[test]
    fn book_status_and_progress_rows_are_localized_without_changing_values() {
        assert_eq!(
            InterfaceLanguage::Vietnamese.text("Reading status"),
            "Trạng thái đọc"
        );
        assert_eq!(InterfaceLanguage::Vietnamese.text("On hold"), "Tạm dừng");
        assert_eq!(
            InterfaceLanguage::Vietnamese.reading_progress_value(42),
            "Hoàn thành 42%"
        );
        assert_eq!(
            InterfaceLanguage::Catalan.text("Reading status"),
            "Estat de lectura"
        );
        assert_eq!(
            InterfaceLanguage::Catalan.reading_progress_value(42),
            "42% completat"
        );
        assert_eq!(
            InterfaceLanguage::Arabic.text("Reading status"),
            "حالة القراءة"
        );
        assert_eq!(
            InterfaceLanguage::Arabic.reading_progress_value(42),
            "42% مكتمل"
        );
        assert_eq!(
            InterfaceLanguage::English.reading_progress_value(42),
            "42% complete"
        );
    }

    #[test]
    fn japanese_locale_translates_core_reader_labels_and_keeps_fallbacks_safe() {
        let language = InterfaceLanguage::Japanese;
        let serialized = serde_json::to_string(&language).unwrap();
        assert_eq!(serialized, "\"japanese\"");
        assert_eq!(
            serde_json::from_str::<InterfaceLanguage>(&serialized).unwrap(),
            language
        );
        assert_eq!(language.wikipedia_language_code(), "ja");
        assert!(!language.is_english());
        assert_eq!(language.text("Reading controls"), "読書コントロール");
        assert_eq!(language.screen_title("Bookmarks"), "ブックマーク");
        assert_eq!(language.navigation_title("Contents"), "目次");
        assert_eq!(language.navigation_english("目次"), "Contents");
        assert_eq!(language.search_title("Search"), "検索");
        assert_eq!(language.search_english("検索"), "Search");
        assert_eq!(language.top_control_title("Bookmarks"), "ブックマーク");
        assert_eq!(language.top_control_english("ブックマーク"), "Bookmarks");
        assert_eq!(language.screen_row_english("レイアウト"), "Layout");
        assert_eq!(language.selection_text("Add note"), "メモを追加");
        assert_eq!(language.reading_progress_value(42), "42% 完了");
        assert_eq!(
            language.screen_title("A book's title"),
            "A book's title",
            "document text must stay unchanged"
        );
        assert_eq!(
            InterfaceLanguage::English.screen_title("Bookmarks"),
            "Bookmarks"
        );

        for &(english, japanese) in super::japanese::JAPANESE_LABELS {
            assert!(!english.is_empty());
            assert!(!japanese.is_empty());
            assert_eq!(InterfaceLanguage::Japanese.text(english), japanese);
            // Synonymous English labels can share a translation ("Search book" and "Find in
            // book"), so the reverse lookup must round-trip, not return this exact label.
            let back = InterfaceLanguage::japanese_english(japanese).unwrap();
            assert_eq!(InterfaceLanguage::Japanese.text(back), japanese);
            assert_eq!(
                InterfaceLanguage::Japanese.footer_settings_title(english),
                japanese
            );
            let back = InterfaceLanguage::Japanese.footer_settings_english(japanese);
            assert_eq!(
                InterfaceLanguage::Japanese.footer_settings_title(back),
                japanese
            );
        }

        for &(english, _) in super::VIETNAMESE_DISPATCHER_LABELS {
            let translated = InterfaceLanguage::Japanese.text(english);
            assert_ne!(
                translated, english,
                "dispatcher action was left untranslated: {english}"
            );
            assert_eq!(
                InterfaceLanguage::Japanese.search_english(translated),
                english,
                "dispatcher search alias did not round-trip: {english}"
            );
        }

        for &(english, _) in super::SCREEN_TITLES {
            let translated = language.screen_title(english);
            assert_ne!(
                translated, english,
                "screen title was left untranslated: {english}"
            );
            assert_eq!(
                InterfaceLanguage::japanese_english(translated),
                Some(english),
                "screen title search alias did not round-trip: {english}"
            );
        }

        let surface_label_tables = [
            super::TOP_CONTROL_LABELS,
            super::PAGE_ACTION_LABELS,
            super::NAVIGATION_LABELS,
            super::SEARCH_LABELS,
            super::LIBRARY_LABELS,
            super::TEXT_STYLE_LABELS,
            super::VIEW_LAYOUT_LABELS,
            super::TEXT_LAYOUT_LABELS,
            super::OTHER_BOTTOM_LABELS,
            super::OTHER_BOTTOM_PREFIXES,
            super::FOOTER_SETTINGS_TITLES,
            super::FOOTER_SETTINGS_STATUSES,
            super::STATUS_BAR_SETTINGS_LABELS,
            super::AUTO_TURN_LABELS,
            super::SELECTION_SETTINGS_LABELS,
            super::READING_PROFILE_LABELS,
        ];
        for table in surface_label_tables {
            for &(english, _) in table {
                let translated = language.text(english);
                assert_ne!(
                    translated, english,
                    "reading control was left untranslated: {english}"
                );
                assert_eq!(
                    InterfaceLanguage::japanese_english(translated),
                    Some(english),
                    "reading-control search alias did not round-trip: {english}"
                );
            }
        }
    }

    #[test]
    fn show_bottom_menu_dispatcher_label_is_localized_in_available_catalogues() {
        assert_eq!(
            InterfaceLanguage::Vietnamese.text("Show bottom menu"),
            "Hiện trình đơn dưới"
        );
        assert_eq!(
            InterfaceLanguage::Catalan.text("Show bottom menu"),
            "Mostra el menú inferior"
        );
        assert_eq!(
            InterfaceLanguage::Arabic.text("Show bottom menu"),
            "إظهار القائمة السفلية"
        );
        assert_eq!(
            InterfaceLanguage::English.text("Show bottom menu"),
            "Show bottom menu"
        );
        assert_eq!(
            InterfaceLanguage::Vietnamese.text("Toggle status bar"),
            "Bật/tắt thanh trạng thái"
        );
        assert_eq!(
            InterfaceLanguage::Catalan.text("Toggle status bar"),
            "Commuta la barra d’estat"
        );
        assert_eq!(
            InterfaceLanguage::Arabic.text("Toggle status bar"),
            "تبديل شريط الحالة"
        );
        assert_eq!(
            InterfaceLanguage::English.text("Toggle status bar"),
            "Toggle status bar"
        );
    }

    #[test]
    fn vietnamese_localizes_all_static_dispatcher_choices_and_keeps_english_aliases() {
        assert_eq!(
            super::VIETNAMESE_DISPATCHER_LABELS.len(),
            crate::app::gestures::Binding::ALL.len()
        );
        for (_, english) in crate::app::gestures::Binding::ALL {
            let translated = InterfaceLanguage::Vietnamese.text(english);
            assert_ne!(
                translated, english,
                "missing Vietnamese dispatcher label: {english}"
            );
            assert_eq!(
                super::vietnamese_dispatcher_english(translated),
                Some(english),
                "Vietnamese dispatcher alias does not round-trip: {english}"
            );
            assert_eq!(
                InterfaceLanguage::Vietnamese.search_english(translated),
                english,
                "menu search does not recognize Vietnamese dispatcher label: {english}"
            );
        }
    }

    #[test]
    fn spanish_locale_persists_and_localizes_core_reader_surfaces() {
        let language = InterfaceLanguage::Spanish;
        assert!(!language.is_english());
        assert!(language.uses_english_fallback());
        assert!(!language.is_rtl());
        assert!(!language.is_vietnamese());
        assert_eq!(language.text("Settings"), "Ajustes");
        assert_eq!(language.screen_title("Book details"), "Detalles del libro");
        assert_eq!(language.navigation_title("Book map"), "Mapa del libro");
        assert_eq!(language.navigation_english("Mapa del libro"), "Book map");
        assert_eq!(language.search_title("Find in book"), "Buscar en el libro");
        assert_eq!(
            language.search_english("Buscar en el libro"),
            "Find in book"
        );
        assert_eq!(language.top_control_title("Contents"), "Contenido");
        assert_eq!(language.top_control_english("Contenido"), "Contents");
        assert_eq!(language.page_action_title("First page"), "Primera página");
        assert_eq!(language.selection_text("Follow link"), "Abrir enlace");
        assert_eq!(language.reading_progress_value(42), "42% completado");
        assert_eq!(serde_json::to_string(&language).unwrap(), "\"spanish\"");
        assert_eq!(
            serde_json::from_str::<InterfaceLanguage>("\"spanish\"").unwrap(),
            language
        );
        let controls = crate::reading_controls::ReadingControls {
            interface_language: language,
            ..Default::default()
        };
        let saved = serde_json::to_value(&controls).unwrap();
        assert_eq!(saved["interface_language"], "spanish");
        let restored: crate::reading_controls::ReadingControls =
            serde_json::from_value(saved).unwrap();
        assert_eq!(restored.interface_language, language);
        for (english, translated) in super::spanish::SPANISH_LABELS {
            assert_eq!(language.text(english), *translated);
            // Synonymous English labels can share a translation, so reverse lookups must
            // round-trip rather than return this exact label.
            let back = InterfaceLanguage::spanish_english(translated).unwrap();
            assert_eq!(language.text(back), *translated);
            assert_eq!(language.footer_settings_title(english), *translated);
            let back = language.footer_settings_english(translated);
            assert_eq!(language.footer_settings_title(back), *translated);
        }
        for (_, english) in crate::app::gestures::Binding::ALL {
            let translated = language.text(english);
            assert_ne!(
                translated, english,
                "missing Spanish dispatcher label: {english}"
            );
            assert_eq!(
                InterfaceLanguage::spanish_english(translated),
                Some(english),
                "Spanish dispatcher search alias does not round-trip: {english}"
            );
        }
        assert_eq!(language.text("A user's book title"), "A user's book title");
    }

    #[test]
    fn arabic_locale_is_persisted_and_marks_only_the_interface_direction() {
        assert!(InterfaceLanguage::Arabic.is_rtl());
        assert!(!InterfaceLanguage::Arabic.is_english());
        assert!(InterfaceLanguage::Arabic.uses_english_fallback());
        assert!(!InterfaceLanguage::Arabic.is_vietnamese());
        assert_eq!(InterfaceLanguage::Arabic.text("Settings"), "الإعدادات");
        assert_eq!(
            serde_json::to_string(&InterfaceLanguage::Arabic).unwrap(),
            "\"arabic\""
        );
        assert_eq!(
            serde_json::from_str::<InterfaceLanguage>("\"arabic\"").unwrap(),
            InterfaceLanguage::Arabic
        );
        let controls = crate::reading_controls::ReadingControls {
            interface_language: InterfaceLanguage::Arabic,
            ..Default::default()
        };
        let saved = serde_json::to_value(&controls).unwrap();
        assert_eq!(saved["interface_language"], "arabic");
        let restored: crate::reading_controls::ReadingControls =
            serde_json::from_value(saved).unwrap();
        assert_eq!(restored.interface_language, InterfaceLanguage::Arabic);
        assert!(!InterfaceLanguage::English.is_rtl());
        assert!(!InterfaceLanguage::Vietnamese.is_rtl());
        assert!(!InterfaceLanguage::Catalan.is_rtl());
    }

    #[test]
    fn catalan_locale_persists_and_translates_every_fixed_reader_screen_title() {
        let language = InterfaceLanguage::Catalan;
        assert!(!language.is_english());
        assert!(language.uses_english_fallback());
        assert_eq!(language.text("Settings"), "Configuració");
        assert_eq!(
            language.screen_title("Reading controls"),
            "Controls de lectura"
        );
        assert_eq!(language.navigation_title("Book map"), "Mapa del llibre");
        assert_eq!(language.navigation_english("Mapa del llibre"), "Book map");
        assert_eq!(
            language.search_title("Find in document"),
            "Cerca al document"
        );
        assert_eq!(
            language.search_english("Cerca al document"),
            "Find in document"
        );
        assert_eq!(language.selection_text("Add note"), "Afegeix una nota");
        for (_, english) in crate::app::gestures::Binding::ALL {
            let translated = language.text(english);
            assert_ne!(
                translated, english,
                "missing Catalan dispatcher label: {english}"
            );
            // Synonymous dispatcher labels can share a translation ("Search book" and
            // "Find in book"), so the reverse lookup must round-trip to it.
            let back = InterfaceLanguage::catalan_english(translated);
            assert_eq!(
                back.map(|back| language.text(back)),
                Some(translated),
                "Catalan dispatcher search alias does not round-trip: {english}"
            );
        }
        for (english, translated) in [
            ("View HTML", "Mostra l’HTML"),
            ("Highlight · choose style", "Ressaltat · tria l’estil"),
            ("Highlight · choose color", "Ressaltat · tria el color"),
            ("Lighten", "Aclareix"),
            ("Underline", "Subratllat"),
            ("Strikethrough", "Ratllat"),
            ("Invert", "Inverteix"),
            ("Red", "Vermell"),
            ("Orange", "Taronja"),
            ("Yellow", "Groc"),
            ("Green", "Verd"),
            ("Olive", "Oliva"),
            ("Cyan", "Cian"),
            ("Blue", "Blau"),
            ("Purple", "Lila"),
            ("Gray", "Gris"),
            (
                "Tap a word to extend · Highlight to save · Copy text",
                "Toca una paraula per ampliar · Ressalta per desar · Copia el text",
            ),
            (
                "Tap another word to extend",
                "Toca una altra paraula per ampliar",
            ),
        ] {
            assert_eq!(language.selection_text(english), translated);
            assert_eq!(
                InterfaceLanguage::catalan_english(translated),
                Some(english)
            );
        }
        assert_eq!(language.text("A user's book title"), "A user's book title");
        assert_eq!(serde_json::to_string(&language).unwrap(), "\"catalan\"");
        assert_eq!(
            serde_json::from_str::<InterfaceLanguage>("\"catalan\"").unwrap(),
            language
        );
        for (title, _) in SCREEN_TITLES {
            assert_ne!(
                language.screen_title(title),
                *title,
                "missing Catalan screen title: {title}"
            );
        }
        for (title, translated) in catalan::CATALAN_NAVIGATION_LABELS {
            assert_eq!(language.navigation_title(title), *translated);
            assert_eq!(language.navigation_english(translated), *title);
        }
        for (title, translated) in catalan::CATALAN_SEARCH_LABELS {
            assert_eq!(language.search_title(title), *translated);
            assert_eq!(language.search_english(translated), *title);
        }
        for (title, translated) in catalan::CATALAN_LIBRARY_LABELS {
            assert_eq!(language.library_title(title), *translated);
            assert_eq!(language.library_english(translated), *title);
        }
        for (title, translated) in catalan::CATALAN_TOP_CONTROL_LABELS {
            assert_eq!(language.top_control_title(title), *translated);
            assert_eq!(language.top_control_english(translated), *title);
        }
        for (title, translated) in catalan::CATALAN_PAGE_ACTION_LABELS {
            assert_eq!(language.page_action_title(title), *translated);
            assert_eq!(language.page_action_english(translated), *title);
        }
        for (label, translated) in catalan::CATALAN_AUTO_TURN_LABELS {
            assert_eq!(language.auto_turn_text(label), *translated);
            assert_eq!(language.auto_turn_english(translated), *label);
        }
        for (label, translated) in catalan::CATALAN_SELECTION_SETTINGS_LABELS {
            assert_eq!(language.selection_settings_text(label), *translated);
            assert_eq!(language.selection_settings_english(translated), *label);
        }
        for (label, translated) in catalan::CATALAN_READ_TIMER_LABELS {
            assert_eq!(language.read_timer_text(label), *translated);
        }
        assert_eq!(language.selection_settings_text("30 seconds"), "30 segons");
        assert_eq!(
            language.selection_settings_english("30 segons"),
            "30 seconds"
        );
        assert_eq!(
            language.selection_settings_text("30 seconds extra"),
            "30 seconds extra"
        );
        assert_eq!(
            language.read_timer_text("Read chapter 4 at 07:30"),
            "Read chapter 4 at 07:30"
        );
        for (title, translated) in catalan::CATALAN_TEXT_STYLE_LABELS {
            assert_eq!(language.text_style_title(title), *translated);
            assert_eq!(language.text_style_english(translated), *title);
        }
        for (title, translated) in catalan::CATALAN_VIEW_LAYOUT_LABELS {
            assert_eq!(language.view_layout_title(title), *translated);
            assert_eq!(language.view_layout_english(translated), *title);
        }
        for (title, translated) in catalan::CATALAN_TEXT_LAYOUT_LABELS {
            assert_eq!(language.text_layout_title(title), *translated);
            assert_eq!(language.text_layout_english(translated), *title);
        }
        for (title, translated) in catalan::CATALAN_OTHER_BOTTOM_LABELS {
            assert_eq!(language.other_bottom_title(title), *translated);
            assert_eq!(language.other_bottom_english(translated), *title);
        }
        for (english, catalan) in catalan::CATALAN_OTHER_BOTTOM_PREFIXES {
            let original = format!("{english}42");
            let translated = format!("{catalan}42");
            assert_eq!(language.other_bottom_title(&original), translated);
            assert_eq!(language.other_bottom_english(&translated), original);
        }
        for (title, translated) in catalan::CATALAN_FOOTER_SETTINGS_TITLES {
            assert_eq!(language.footer_settings_title(title), *translated);
            assert_eq!(language.footer_settings_english(translated), *title);
        }
        for (status, translated) in catalan::CATALAN_FOOTER_SETTINGS_STATUSES {
            assert_eq!(language.footer_settings_status(status), *translated);
        }
        for (label, translated) in catalan::CATALAN_STATUS_BAR_SETTINGS_LABELS {
            assert_eq!(language.status_bar_settings_text(label), *translated);
            assert_eq!(language.status_bar_settings_english(translated), *label);
        }
        for (label, translated) in catalan::CATALAN_READING_FONT_LABELS {
            assert_eq!(language.reading_font_text(label), *translated);
        }
        for (label, translated) in catalan::CATALAN_BOTTOM_TYPOGRAPHY_LABELS {
            assert_eq!(language.bottom_typography_text(label), *translated);
            assert_eq!(language.bottom_typography_english(translated), *label);
        }
        assert_eq!(
            language.text_style_title("Fine tune · 125"),
            "Ajust fi · 125"
        );
        assert_eq!(
            language.text_style_english("Ajust fi · 125"),
            "Fine tune · 125"
        );
        for (english, catalan) in [
            ("Side margins · 12", "Marges laterals · 12"),
            ("Fine · 3", "Ajust fi · 3"),
            ("Repeated lines · 2", "Línies repetides · 2"),
        ] {
            assert_eq!(language.text_layout_title(english), catalan);
            assert_eq!(language.text_layout_english(catalan), english);
        }
    }

    #[test]
    fn catalan_bookmark_browser_and_saved_mark_settings_are_localized() {
        let language = InterfaceLanguage::Catalan;
        for (english, translated) in catalan::CATALAN_BOOKMARK_BROWSER_LABELS {
            assert_eq!(language.bookmark_text(english), *translated);
        }
        for (english, translated) in catalan::CATALAN_BOOKMARK_LIST_SETTINGS_LABELS {
            assert_eq!(language.bookmark_list_settings_text(english), *translated);
            assert_eq!(
                language.bookmark_list_settings_english(translated),
                *english
            );
        }
        for (english, _) in BOOKMARK_LIST_SETTINGS_LABELS {
            // A word Catalan spells as English does is listed explicitly.
            let same_word = catalan::CATALAN_BOOKMARK_LIST_SETTINGS_LABELS
                .iter()
                .any(|(source, translated)| source == english && translated == english);
            if same_word {
                continue;
            }
            assert_ne!(
                language.bookmark_list_settings_text(english),
                *english,
                "missing Catalan saved-mark control: {english}"
            );
        }
        assert_eq!(
            language.bookmark_list_settings_detail("Automatic (42)"),
            "Automàtic (42)"
        );
        assert_eq!(
            language.bookmark_list_settings_detail("Automatic (42x)"),
            "Automatic (42x)"
        );
        assert_eq!(language.bookmark_counts(1, 2), "1 marca en 2 llibres");
        assert_eq!(language.bookmark_books_count(1), "1 llibre");
        assert_eq!(language.bookmark_books_remaining(3), "3 llibres restants");
        assert_eq!(language.bookmark_mark_count(2), "2 marques");
        assert_eq!(
            language.bookmark_selected_count(2),
            "2 elements seleccionats"
        );
        assert_eq!(language.bookmark_page(2, 9), "2 de 9");
        assert_eq!(
            language.bookmark_delete_selected_text(3, true),
            "Vols suprimir les 3 notes seleccionades d’aquest llibre?"
        );
        assert_eq!(
            language.bookmark_delete_selected_text(2, false),
            "Vols suprimir les 2 marques seleccionades d’aquest llibre?"
        );
        assert_eq!(
            language.bookmark_text("A reader's private note"),
            "A reader's private note"
        );
    }

    #[test]
    fn catalan_reading_history_calendar_options_localize_fixed_copy_only() {
        let language = InterfaceLanguage::Catalan;
        for (english, catalan) in catalan::CATALAN_HISTORY_CALENDAR_LABELS {
            assert_eq!(language.history_calendar_text(english), *catalan);
        }
        for (english, translated) in [
            ("Sunday", "Diumenge"),
            ("Daily timeline starts at", "La cronologia diària comença a"),
            ("Set time", "Estableix l’hora"),
        ] {
            assert_eq!(language.history_calendar_text(english), translated);
        }
        assert_eq!(language.history_calendar_text("23:15"), "23:15");
        assert_eq!(
            language.history_calendar_text("Reading on 2026-12-07"),
            "Reading on 2026-12-07"
        );
    }

    #[test]
    fn arabic_core_reader_labels_keep_english_search_aliases_and_user_text() {
        let language = InterfaceLanguage::Arabic;
        assert_eq!(
            language.screen_title("Reading controls"),
            "عناصر التحكم بالقراءة"
        );
        assert_eq!(language.navigation_title("Book map"), "خريطة الكتاب");
        assert_eq!(language.navigation_english("خريطة الكتاب"), "Book map");
        assert_eq!(language.search_title("Translate page"), "ترجمة الصفحة");
        assert_eq!(language.search_english("ترجمة الصفحة"), "Translate page");
        assert_eq!(language.selection_text("Follow link"), "فتح الرابط");
        assert_eq!(language.selection_text("Note"), "ملاحظة");
        assert_eq!(language.selection_text("Add note"), "إضافة ملاحظة");
        assert_eq!(language.text("A user's book title"), "A user's book title");
    }

    #[test]
    fn arabic_top_reading_controls_are_localized_and_searchable_by_english() {
        let language = InterfaceLanguage::Arabic;
        for &(english, _) in TOP_CONTROL_LABELS {
            let translated = language.top_control_title(english);
            assert_ne!(translated, english, "missing Arabic top control: {english}");
            assert_eq!(
                language.top_control_english(translated),
                english,
                "top-control alias did not round-trip: {english}"
            );
            assert_eq!(
                language.search_english(translated),
                english,
                "menu-search alias did not round-trip: {english}"
            );
        }
    }

    #[test]
    fn arabic_page_browser_actions_are_localized_and_searchable_by_english() {
        let language = InterfaceLanguage::Arabic;
        for &(english, _) in PAGE_ACTION_LABELS {
            let translated = language.page_action_title(english);
            assert_ne!(translated, english, "missing Arabic page action: {english}");
            assert_eq!(
                language.page_action_english(translated),
                english,
                "page action alias did not round-trip: {english}"
            );
        }
    }

    #[test]
    fn arabic_reading_and_library_screen_titles_are_translated() {
        let language = InterfaceLanguage::Arabic;
        for (title, _) in SCREEN_TITLES {
            assert_ne!(
                language.screen_title(title),
                *title,
                "missing Arabic screen title: {title}"
            );
        }
        for (title, _) in LIBRARY_LABELS {
            let translated = language.library_title(title);
            assert_ne!(translated, *title, "missing Arabic Library action: {title}");
            assert_eq!(language.library_english(translated), *title);
        }
    }

    #[test]
    fn add_note_selection_action_is_localized_in_supported_languages() {
        assert_eq!(
            InterfaceLanguage::Vietnamese.selection_text("Add note"),
            "Thêm ghi chú"
        );
        assert_eq!(
            InterfaceLanguage::Arabic.selection_text("Add note"),
            "إضافة ملاحظة"
        );
        assert_eq!(
            InterfaceLanguage::English.selection_text("Add note"),
            "Add note"
        );
        assert_eq!(
            InterfaceLanguage::Catalan.selection_text("Add note"),
            "Afegeix una nota"
        );
    }

    #[test]
    fn vietnamese_book_review_editor_localizes_fixed_copy_only() {
        let language = InterfaceLanguage::Vietnamese;
        assert_eq!(
            language.book_review_text("Book rating and review"),
            "Đánh giá và nhận xét sách"
        );
        assert_eq!(
            language.book_review_text("Tap a selected star again to clear the rating."),
            "Chạm lại ngôi sao đã chọn để xóa đánh giá."
        );
        assert_eq!(language.book_review_text("Review"), "Nhận xét");
        assert_eq!(
            language.book_review_text("My personal review"),
            "My personal review"
        );
    }

    #[test]
    fn vietnamese_read_timer_controls_localize_fixed_copy_and_keep_dynamic_text() {
        let language = InterfaceLanguage::Vietnamese;
        for (source, translated) in [
            ("Read timer", "Hẹn giờ đọc"),
            ("Set interval", "Đặt thời lượng"),
            ("Set alarm", "Đặt báo thức"),
            ("Expiry message", "Thông báo khi hết giờ"),
            ("Show in header", "Hiện trong thanh đầu"),
            ("Show in footer", "Hiện trong thanh chân"),
            ("Hours", "Giờ"),
            ("Minutes", "Phút"),
            ("New line", "Dòng mới"),
            ("Done", "Xong"),
        ] {
            assert_eq!(language.read_timer_text(source), translated);
        }
        assert_eq!(
            InterfaceLanguage::English.read_timer_text("Read timer"),
            "Read timer"
        );
        assert_eq!(
            language.read_timer_text("Read chapter 4 at 07:30"),
            "Read chapter 4 at 07:30"
        );
        assert_eq!(language.read_timer_text("Time is up"), "Time is up");
    }

    #[test]
    fn unsupported_reading_action_feedback_is_localized_without_changing_english() {
        let message = "This action isn't available in the current reading view";
        assert_eq!(
            InterfaceLanguage::Vietnamese.reading_action_feedback(message),
            "Tác vụ này không khả dụng trong chế độ đọc hiện tại"
        );
        assert_eq!(
            InterfaceLanguage::English.reading_action_feedback(message),
            message
        );
    }

    #[test]
    fn vietnamese_localizes_fixed_reader_screen_titles_added_for_existing_flows() {
        let language = InterfaceLanguage::Vietnamese;
        for title in [
            "Add multiswipe action",
            "Book map settings",
            "Choose gesture action",
            "Delete PDF highlights?",
            "Double-tap interval",
            "Duration format",
            "Edit multiswipe action",
            "Font test",
            "Gesture QuickMenu options",
            "Gesture QuickMenu position",
            "Gesture action behavior",
            "Gesture sequence action",
            "Import vocabulary",
            "Keyboard tap interval",
            "Library layout",
            "Long-press interval",
            "Monospace font scaling",
            "Multiswipe action behavior",
            "Multiswipe action sequence",
            "Pages to turn",
            "Panel zoom",
            "Profile actions",
            "Profile rotation modes",
            "Quick menu options",
            "Quick menu position",
            "Rename gesture action",
            "Rename quick menu action",
            "Saved fixed-page zoom",
            "Saved profile font",
            "Scan white level",
            "Swipe interval",
            "Tap interval",
            "Two-finger tap duration",
            "Wikipedia article folder",
            "Write PDF highlights?",
            "Zoom factor",
        ] {
            assert_ne!(language.screen_title(title), title, "missing: {title}");
        }
    }

    #[test]
    fn english_book_review_copy_remains_unchanged() {
        assert_eq!(
            InterfaceLanguage::English.book_review_text("Book rating and review"),
            "Book rating and review"
        );
    }

    #[test]
    fn vietnamese_font_and_typography_catalog_entries_round_trip_to_their_labels() {
        let language = InterfaceLanguage::Vietnamese;
        for (english, vietnamese) in READING_FONT_LABELS {
            assert_eq!(
                language.reading_font_text(english),
                *vietnamese,
                "font label: {english}"
            );
        }
        for (english, vietnamese) in BOTTOM_TYPOGRAPHY_LABELS {
            assert_eq!(
                language.bottom_typography_text(english),
                *vietnamese,
                "typography label: {english}"
            );
        }
    }

    #[test]
    fn vietnamese_missing_key_audit_labels_have_translations() {
        let language = InterfaceLanguage::Vietnamese;
        for (source, translated) in [("Reset highlighted text", "Đặt lại văn bản tô sáng")]
        {
            assert_eq!(language.annotation_text(source), translated);
        }
        for (source, translated) in [
            ("Hide chapter headings", "Ẩn tiêu đề chương"),
            ("Pinned location", "Vị trí đã ghim"),
            ("Show all chapter levels", "Hiện mọi cấp chương"),
            ("Show top-level headings", "Hiện tiêu đề cấp cao nhất"),
        ] {
            assert_eq!(language.book_map_text(source), translated);
        }
        for (source, translated) in [
            ("Back to source folder", "Quay lại thư mục nguồn"),
            ("Choose book cover", "Chọn bìa sách"),
            (
                "Image · Use as this book's cover",
                "Hình ảnh · Dùng làm bìa sách này",
            ),
            (
                "Return to the book's original folder",
                "Trở lại thư mục ban đầu của sách",
            ),
            (
                "Tap an image to use it as this book's cover",
                "Chạm vào hình ảnh để dùng làm bìa sách này",
            ),
        ] {
            assert_eq!(language.library_view_text(source), translated);
        }
        for (source, translated) in [
            ("Read online", "Đọc trực tuyến"),
            ("Read saved EPUB", "Đọc EPUB đã lưu"),
            (
                "This article has a saved EPUB in Documents.",
                "Bài viết này có EPUB đã lưu trong Documents.",
            ),
        ] {
            assert_eq!(language.navigation_popup_text(source), translated);
        }
        assert_eq!(language.online_popup_text("Languages"), "Ngôn ngữ");
        assert_eq!(language.skim_text("Page preview"), "Xem trước trang");
        for (source, translated) in [
            ("Apply on read timer expiry", "Áp dụng khi hết giờ đọc"),
            ("Choose a saved zoom mode", "Chọn chế độ thu phóng đã lưu"),
            ("Current book", "Sách hiện tại"),
            ("Current custom zoom", "Mức thu phóng tùy chỉnh hiện tại"),
            ("Current folder", "Thư mục hiện tại"),
            ("Facing pages are enabled", "Đang bật trang đối diện"),
            ("Fit axis", "Trục vừa khít"),
            ("Page overlap styles", "Kiểu chồng lấn trang"),
            (
                "Tile and manual zoom require single-page mode",
                "Thu phóng theo ô và thủ công yêu cầu chế độ một trang",
            ),
            ("Zoom and fit", "Thu phóng và vừa trang"),
            ("Zoom to", "Thu phóng đến"),
        ] {
            assert_eq!(language.reading_profile_text(source), translated);
        }
        assert_eq!(language.vocabulary_settings_text("Folder"), "Thư mục");
    }
}
